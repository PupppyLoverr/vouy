//! Mask shapes as single channel pictures.

use rayon::prelude::*;
use vv_core::MaskMode;

/// One number per pixel, 0 to 1.
#[derive(Clone, Debug)]
pub struct Plane {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}

impl Plane {
    pub fn from_rows(w: usize, h: usize, f: impl Fn(usize, &mut [f32]) + Sync) -> Plane {
        let mut v = vec![0.0; w * h];
        v.par_chunks_mut(w.max(1)).enumerate().for_each(|(y, row)| f(y, row));
        Plane { w, h, v }
    }

    #[inline]
    pub fn row(&self, y: usize) -> &[f32] {
        &self.v[y * self.w..][..self.w]
    }

    fn map(&mut self, f: impl Fn(f32) -> f32 + Sync) {
        self.v.par_chunks_mut(1 << 14).for_each(|c| c.iter_mut().for_each(|v| *v = f(*v)));
    }

    fn turned(&self) -> Plane {
        Plane::from_rows(self.h, self.w, |x, row| row.iter_mut().enumerate().for_each(|(y, v)| *v = self.v[y * self.w + x]))
    }

    /// Smooth read at pixel coordinates. Edges repeat.
    #[inline]
    fn sample(&self, x: f32, y: f32) -> f32 {
        let (x, y) = ((x - 0.5).clamp(0.0, self.w as f32 - 1.0), (y - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let g = |x: usize, y: usize| self.v[y * self.w + x];
        let (a, b) = (g(x0, y0) + (g(x1, y0) - g(x0, y0)) * fx, g(x0, y1) + (g(x1, y1) - g(x0, y1)) * fx);
        a + (b - a) * fy
    }
}

/// Where the pixels of a plane are, in layer units from the centre of the layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub size: (usize, usize),
    pub origin: [f64; 2],
    pub density: [f64; 2],
}

impl Grid {
    fn mean(&self) -> f64 {
        (self.density[0] * self.density[1]).abs().sqrt()
    }
}

/// The settings of one mask at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub center: [f64; 2],
    pub size: [f64; 2],
    pub rotation: f64,
    pub feather: f64,
    pub expand: f64,
    pub opacity: f32,
    pub roundness: f64,
}

pub enum Outline<'a> {
    Rectangle,
    Ellipse,
    Path(&'a [[f64; 6]]),
}

/// Draws a shape on a layer of the given size.
pub fn shape(outline: &Outline, look: &Look, layer: [f64; 2], grid: &Grid) -> Plane {
    let sigma = look.feather.max(0.0) * grid.mean() / 4.0;
    if sigma < 0.15 {
        return hard(outline, look, layer, grid);
    }
    // A soft edge has no detail, so it is drawn smaller. The extra border keeps edges at the layer's rim honest.
    let q = (sigma / 4.0).floor().max(1.0);
    let pad = (3.0 * sigma / q).ceil() + 2.0;
    let coarse = Grid {
        size: ((grid.size.0 as f64 / q).ceil() as usize + 2 * pad as usize, (grid.size.1 as f64 / q).ceil() as usize + 2 * pad as usize),
        origin: std::array::from_fn(|i| grid.origin[i] - pad * q / grid.density[i]),
        density: grid.density.map(|d| d / q),
    };
    let soft = blur(hard(outline, look, layer, &coarse), sigma / q);
    let (q, pad) = (q as f32, pad as f32);
    Plane::from_rows(grid.size.0, grid.size.1, |y, row| {
        let v = (y as f32 + 0.5) / q + pad;
        row.iter_mut().enumerate().for_each(|(x, o)| *o = soft.sample((x as f32 + 0.5) / q + pad, v));
    })
}

/// Grows or shrinks, then softens a mask that came from a picture.
pub fn refine(p: Plane, look: &Look, density: f64) -> Plane {
    let p = if look.expand.abs() * density > 0.05 { grow(&p, look.expand * density) } else { p };
    let sigma = look.feather.max(0.0) * density / 4.0;
    if sigma < 0.15 { p } else { blur(p, sigma) }
}

fn hard(outline: &Outline, look: &Look, layer: [f64; 2], g: &Grid) -> Plane {
    let center = [(look.center[0] - 0.5) * layer[0], (look.center[1] - 0.5) * layer[1]];
    let half = [look.size[0].abs() * layer[0] / 2.0, look.size[1].abs() * layer[1] / 2.0];
    let (s, c) = look.rotation.to_radians().sin_cos();
    let k = g.mean() as f32;
    let place = |distance: &(dyn Fn(f32, f32) -> f32 + Sync)| {
        Plane::from_rows(g.size.0, g.size.1, |y, row| {
            let ly = g.origin[1] + (y as f64 + 0.5) / g.density[1] - center[1];
            for (x, o) in row.iter_mut().enumerate() {
                let lx = g.origin[0] + (x as f64 + 0.5) / g.density[0] - center[0];
                *o = (0.5 - distance((lx * c + ly * s) as f32, (ly * c - lx * s) as f32) * k).clamp(0.0, 1.0);
            }
        })
    };
    let half_grown = [half[0] + look.expand, half[1] + look.expand];
    match outline {
        Outline::Rectangle | Outline::Ellipse if half_grown[0] <= 0.0 || half_grown[1] <= 0.0 => {
            Plane { w: g.size.0, h: g.size.1, v: vec![0.0; g.size.0 * g.size.1] }
        }
        Outline::Rectangle => {
            let round = (look.roundness / 100.0).clamp(0.0, 1.0) * half[0].min(half[1]);
            let r = (round + look.expand * (round > 0.0) as u8 as f64).clamp(0.0, half_grown[0].min(half_grown[1])) as f32;
            let (hx, hy) = (half_grown[0] as f32, half_grown[1] as f32);
            place(&move |x, y| {
                let (qx, qy) = (x.abs() - hx + r, y.abs() - hy + r);
                qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
            })
        }
        Outline::Ellipse => {
            // Full roundness turns the oval into a circle.
            let (small, round) = (half_grown[0].min(half_grown[1]), (look.roundness / 100.0).clamp(0.0, 1.0));
            let (rx, ry) = ((half_grown[0] + (small - half_grown[0]) * round) as f32, (half_grown[1] + (small - half_grown[1]) * round) as f32);
            place(&move |x, y| {
                let near = (x / rx).hypot(y / ry);
                let slope = (x / (rx * rx)).hypot(y / (ry * ry));
                if slope < 1e-9 { -rx.min(ry) } else { near * (near - 1.0) / slope }
            })
        }
        Outline::Path(points) => {
            // The path is already in layer space. Centre, size and rotation move it from there.
            let zoom = [look.size[0] * 2.0, look.size[1] * 2.0];
            let line: Vec<[f64; 2]> = flatten(points, [layer[0] * g.density[0] * zoom[0], layer[1] * g.density[1] * zoom[1]])
                .into_iter()
                .map(|p| {
                    let (x, y) = ((p[0] - 0.5) * layer[0] * zoom[0], (p[1] - 0.5) * layer[1] * zoom[1]);
                    let (x, y) = (x * c - y * s + center[0], x * s + y * c + center[1]);
                    [(x - g.origin[0]) * g.density[0], (y - g.origin[1]) * g.density[1]]
                })
                .collect();
            let p = fill(&line, g.size.0, g.size.1);
            if look.expand.abs() * g.mean() > 0.05 { grow(&p, look.expand * g.mean()) } else { p }
        }
    }
}

/// Bezier points to a closed line, fine enough for a layer of `px` pixels.
fn flatten(points: &[[f64; 6]], px: [f64; 2]) -> Vec<[f64; 2]> {
    let mut out = vec![];
    for (i, a) in points.iter().enumerate() {
        let b = &points[(i + 1) % points.len()];
        let (p0, p1, p2, p3) = ([a[0], a[1]], [a[0] + a[4], a[1] + a[5]], [b[0] + b[2], b[1] + b[3]], [b[0], b[1]]);
        out.push(p0);
        if a[4] == 0.0 && a[5] == 0.0 && b[2] == 0.0 && b[3] == 0.0 {
            continue;
        }
        let len = |a: [f64; 2], b: [f64; 2]| ((b[0] - a[0]) * px[0]).hypot((b[1] - a[1]) * px[1]);
        let n = ((len(p0, p1) + len(p1, p2) + len(p2, p3)).sqrt() * 1.5).ceil().clamp(4.0, 200.0) as usize;
        for k in 1..n {
            let t = k as f64 / n as f64;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            out.push(std::array::from_fn(|c| w[0] * p0[c] + w[1] * p1[c] + w[2] * p2[c] + w[3] * p3[c]));
        }
    }
    out
}

/// Exact area coverage of a closed outline in pixel coordinates.
fn fill(line: &[[f64; 2]], w: usize, h: usize) -> Plane {
    // Each edge adds its signed area to the pixels it crosses; a running sum along the row then fills the inside.
    let stride = w + 2;
    let mut acc = vec![0.0f32; stride * h];
    let mut edge = |a: [f64; 2], b: [f64; 2]| {
        if (a[1] - b[1]).abs() < 1e-12 {
            return;
        }
        let (dir, a, b) = if a[1] < b[1] { (1.0, a, b) } else { (-1.0, b, a) };
        let slope = (b[0] - a[0]) / (b[1] - a[1]);
        let (top, bottom) = (a[1].max(0.0), b[1].min(h as f64));
        let mut y = top;
        while y < bottom - 1e-12 {
            let row = y.floor() as usize;
            let next = bottom.min(row as f64 + 1.0);
            let dy = next - y;
            let (xa, xb) = (a[0] + (y - a[1]) * slope, a[0] + (next - a[1]) * slope);
            let (l, r) = (xa.min(xb).clamp(0.0, w as f64), xa.max(xb).clamp(0.0, w as f64));
            let line = &mut acc[row * stride..][..stride];
            let area = dir * dy;
            let (i0, i1) = (l.floor() as usize, r.floor() as usize);
            if i0 == i1 || r - l < 1e-9 {
                let mid = (l + r) / 2.0 - i0 as f64;
                line[i0] += (area * (1.0 - mid)) as f32;
                line[i0 + 1] += (area * mid) as f32;
            } else {
                // Spread the edge over the columns it passes, by the share of its length in each.
                let per = area / (r - l);
                let mut x = l;
                for i in i0..=i1.min(w) {
                    let to = r.min(i as f64 + 1.0);
                    let part = (to - x) * per;
                    let mid = (x + to) / 2.0 - i as f64;
                    line[i] += (part * (1.0 - mid)) as f32;
                    line[i + 1] += (part * mid) as f32;
                    x = to;
                    if x >= r {
                        break;
                    }
                }
            }
            y = next;
        }
    };
    for i in 0..line.len() {
        edge(line[i], line[(i + 1) % line.len()]);
    }
    Plane::from_rows(w, h, |y, row| {
        let mut sum = 0.0;
        for (o, a) in row.iter_mut().zip(&acc[y * stride..]) {
            sum += a;
            *o = sum.abs().min(1.0);
        }
    })
}

/// Moves the edge of a mask by a distance in pixels, outwards when positive.
fn grow(p: &Plane, by: f64) -> Plane {
    const FAR: f32 = 1e12;
    let squared = |inside: bool| {
        let seed = Plane::from_rows(p.w, p.h, |y, row| {
            for (o, v) in row.iter_mut().zip(p.row(y)) {
                let v = if inside { 1.0 - v } else { *v };
                *o = if v >= 0.999 {
                    0.0
                } else if v <= 0.001 {
                    FAR
                } else {
                    (1.0 - v).powi(2)
                };
            }
        });
        let across = Plane::from_rows(p.w, p.h, |y, row| nearest(seed.row(y), row));
        let turned = across.turned();
        Plane::from_rows(p.h, p.w, |y, row| nearest(turned.row(y), row)).turned()
    };
    // Distances run from the centre of the last full pixel, so half a pixel is taken off on both sides.
    let (out, inn) = (squared(false), squared(true));
    let by = by as f32;
    Plane::from_rows(p.w, p.h, |y, row| {
        for ((o, a), b) in row.iter_mut().zip(out.row(y)).zip(inn.row(y)) {
            let d = if *a > 0.0 { a.min(FAR).sqrt() - 0.5 } else { 0.5 - b.min(FAR).sqrt() };
            *o = (0.5 - (d - by)).clamp(0.0, 1.0);
        }
    })
}

/// Lower envelope of parabolas: the squared distance to the nearest seed along one line.
fn nearest(f: &[f32], out: &mut [f32]) {
    let n = f.len();
    let (mut v, mut z) = (vec![0usize; n], vec![0.0f64; n + 1]);
    let mut k = 0;
    (z[0], z[1]) = (f64::NEG_INFINITY, f64::INFINITY);
    let g = |i: usize| f[i] as f64 + (i * i) as f64;
    for q in 1..n {
        let mut s = (g(q) - g(v[k])) / (2.0 * (q - v[k]) as f64);
        while s <= z[k] {
            k -= 1;
            s = (g(q) - g(v[k])) / (2.0 * (q - v[k]) as f64);
        }
        k += 1;
        v[k] = q;
        (z[k], z[k + 1]) = (s, f64::INFINITY);
    }
    k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let d = q as f64 - v[k] as f64;
        *o = (d * d + f[v[k]] as f64) as f32;
    }
}

/// A round blur. Edges repeat.
pub fn blur(p: Plane, sigma: f64) -> Plane {
    if sigma < 0.15 {
        return p;
    }
    let once = |p: &Plane| if sigma < 3.0 { kernel(p, sigma) } else { boxes(p, sigma) };
    once(&once(&p).turned()).turned()
}

fn kernel(p: &Plane, sigma: f64) -> Plane {
    let r = (3.0 * sigma).ceil() as i64;
    let mut k: Vec<f32> = (-r..=r).map(|i| (-((i * i) as f64) / (2.0 * sigma * sigma)).exp() as f32).collect();
    let sum: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= sum);
    Plane::from_rows(p.w, p.h, |y, row| {
        let src = p.row(y);
        for (x, o) in row.iter_mut().enumerate() {
            *o = k.iter().enumerate().map(|(i, k)| src[(x as i64 + i as i64 - r).clamp(0, p.w as i64 - 1) as usize] * k).sum();
        }
    })
}

/// Three running means in a row come close to a round blur at any size.
fn boxes(p: &Plane, sigma: f64) -> Plane {
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let small = (((ideal - 1.0) / 2.0).floor() * 2.0 + 1.0).max(1.0);
    let few = ((12.0 * sigma * sigma - 3.0 * small * small - 12.0 * small - 9.0) / (-4.0 * small - 4.0)).round().clamp(0.0, 3.0) as usize;
    let radii: [usize; 3] = std::array::from_fn(|i| (if i < few { small as usize } else { small as usize + 2 }) / 2);
    Plane::from_rows(p.w, p.h, |y, row| {
        let mut a = p.row(y).to_vec();
        for r in radii {
            let n = a.len() as i64;
            let at = |i: i64| a[i.clamp(0, n - 1) as usize] as f64;
            let mut sum: f64 = (-(r as i64)..=r as i64).map(at).sum();
            let k = 1.0 / (2 * r + 1) as f64;
            for (x, o) in row.iter_mut().enumerate() {
                *o = (sum * k) as f32;
                sum += at(x as i64 + r as i64 + 1) - at(x as i64 - r as i64);
            }
            a.copy_from_slice(row);
        }
    })
}

/// Joins masks from first to last.
pub fn combine(list: Vec<(MaskMode, bool, f32, std::sync::Arc<Plane>)>) -> Option<Plane> {
    let first = list.first()?;
    // Without anything to cut from, the first mask cuts the whole layer.
    let start = if first.0 == MaskMode::Add { 0.0 } else { 1.0 };
    let mut out = Plane { w: first.3.w, h: first.3.h, v: vec![start; first.3.v.len()] };
    for (mode, invert, opacity, p) in &list {
        out.v.par_chunks_mut(1 << 14).zip(p.v.par_chunks(1 << 14)).for_each(|(o, p)| {
            for (o, m) in o.iter_mut().zip(p) {
                let m = if *invert { 1.0 - m } else { *m } * opacity;
                *o = match mode {
                    MaskMode::Add => *o + m - *o * m,
                    MaskMode::Subtract => *o * (1.0 - m),
                    MaskMode::Intersect => *o * m,
                };
            }
        });
    }
    out.map(|v| v.clamp(0.0, 1.0));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOK: Look = Look { center: [0.5, 0.5], size: [0.5, 0.5], rotation: 0.0, feather: 0.0, expand: 0.0, opacity: 1.0, roundness: 0.0 };

    fn grid(w: usize, h: usize) -> Grid {
        Grid { size: (w, h), origin: [w as f64 / -2.0, h as f64 / -2.0], density: [1.0, 1.0] }
    }

    fn area(p: &Plane) -> f64 {
        p.v.iter().map(|v| *v as f64).sum()
    }

    #[test]
    fn shapes_have_the_right_area() {
        let (g, size) = (grid(200, 100), [200.0, 100.0]);
        assert_eq!(area(&shape(&Outline::Rectangle, &LOOK, size, &g)), 5000.0);
        let e = area(&shape(&Outline::Ellipse, &LOOK, size, &g));
        assert!((e - std::f64::consts::PI * 50.0 * 25.0).abs() < 12.0, "{e}");
        let c = area(&shape(&Outline::Ellipse, &Look { roundness: 100.0, ..LOOK }, size, &g));
        assert!((c - std::f64::consts::PI * 625.0).abs() < 8.0, "{c}");
        let r = area(&shape(&Outline::Rectangle, &Look { rotation: 30.0, ..LOOK }, size, &g));
        assert!((r - 5000.0).abs() < 10.0, "{r}");
        let grown = area(&shape(&Outline::Rectangle, &Look { expand: 5.0, ..LOOK }, size, &g));
        assert_eq!(grown, 110.0 * 60.0);
    }

    #[test]
    fn paths_match_rectangles() {
        let (g, size) = (grid(200, 100), [200.0, 100.0]);
        let sq = [[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]].map(|p| [p[0], p[1], 0.0, 0.0, 0.0, 0.0]);
        for look in [LOOK, Look { rotation: 20.0, center: [0.4, 0.55], ..LOOK }, Look { center: [0.02, 0.5], ..LOOK }] {
            let a = shape(&Outline::Rectangle, &look, size, &g);
            let b = shape(&Outline::Path(&sq), &look, size, &g);
            let worst = a.v.iter().zip(&b.v).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 0.3 && (area(&a) - area(&b)).abs() < 12.0, "{look:?} {worst} {} {}", area(&a), area(&b));
        }
        let grown = shape(&Outline::Path(&sq), &Look { expand: 4.0, ..LOOK }, size, &g);
        let want = 5000.0 + 4.0 * 300.0 + std::f64::consts::PI * 16.0;
        assert!((area(&grown) - want).abs() < 15.0, "{} {want}", area(&grown));
        let shrunk = shape(&Outline::Path(&sq), &Look { expand: -4.0, ..LOOK }, size, &g);
        assert!((area(&shrunk) - 92.0 * 42.0).abs() < 10.0, "{}", area(&shrunk));
    }

    #[test]
    fn feather_keeps_the_edge_in_place() {
        let (g, size) = (grid(300, 200), [300.0, 200.0]);
        for feather in [2.0, 8.0, 30.0, 60.0] {
            let p = shape(&Outline::Rectangle, &Look { feather, ..LOOK }, size, &g);
            let edge = (p.row(100)[74] + p.row(100)[75]) / 2.0;
            assert!((edge - 0.5).abs() < 0.03, "{feather}: {edge}");
            assert!((p.row(100)[150] - 1.0).abs() < 0.02 && p.row(100)[2] < 0.02);
        }
        // A mask that fills the layer still fades at its rim.
        let p = shape(&Outline::Rectangle, &Look { size: [1.0, 1.0], feather: 40.0, ..LOOK }, size, &g);
        assert!((p.row(100)[0] - 0.5).abs() < 0.05, "{}", p.row(100)[0]);
    }

    #[test]
    fn modes_combine() {
        let p = |v: f32| std::sync::Arc::new(Plane { w: 1, h: 1, v: vec![v] });
        let run = |l: Vec<(MaskMode, bool, f32, std::sync::Arc<Plane>)>| combine(l).unwrap().v[0];
        use MaskMode::*;
        assert_eq!(run(vec![(Add, false, 1.0, p(0.5)), (Add, false, 1.0, p(0.5))]), 0.75);
        assert_eq!(run(vec![(Subtract, false, 1.0, p(0.25))]), 0.75);
        assert_eq!(run(vec![(Add, true, 1.0, p(0.25)), (Intersect, false, 0.5, p(1.0))]), 0.375);
        assert_eq!(run(vec![(Add, false, 1.0, p(1.0)), (Subtract, false, 1.0, p(1.0))]), 0.0);
    }
}
