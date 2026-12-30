//! The number work of the glass effect: a distance field and the lens over it.

use crate::ffi;

/// One cell of a [`Field`]: smoothed depth inside the outline, its slope, and the exact depth.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    pub depth: f32,
    pub gx: f32,
    pub gy: f32,
    pub edge: f32,
}

/// Signed distances to the outline of a shape, in cells, positive inside.
#[derive(Clone, Debug, Default)]
pub struct Field {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Cell>,
    /// Largest distance inside the shape, at most the limit it was built with.
    pub depth: f32,
}

impl Field {
    /// Measures the shape in `mask`, which needs an empty border of one cell. Distances stop at
    /// `limit` cells, ridges are smoothed over `smooth` (0..1) of the depth. `None` when the
    /// sizes do not fit or the shape is empty.
    pub fn build(mask: &[u8], width: usize, height: usize, limit: f32, smooth: f32) -> Option<Self> {
        if width.checked_mul(height) != Some(mask.len()) || mask.len() > 1 << 26 || !(limit.is_finite() && limit > 0.) {
            return None;
        }
        let smooth = if smooth.is_finite() { smooth.clamp(0., 1.) } else { 0. };
        let mut cells = vec![Cell::default(); mask.len()];
        // SAFETY: pure arithmetic on the sizes.
        let mut scratch = vec![0f32; unsafe { ffi::vdk_field_scratch(width, height) }];
        // SAFETY: `mask` and `cells` hold width * height items, the scratch its own length.
        let depth = unsafe { ffi::vdk_field_build(mask.as_ptr(), width, height, limit, smooth, scratch.as_mut_ptr(), scratch.len(), cells.as_mut_ptr()) };
        (depth > 0.).then_some(Self { width, height, cells, depth })
    }
}

pub const LUT_STEPS: usize = 256;

/// See `Params` in `zig/src/lens.zig`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lens {
    pub field: [f32; 6],
    pub spread: [f32; 4],
    pub normal: [f32; 4],
    pub depth: f32,
    pub rim: f32,
    pub pixel: f32,
    pub light: [f32; 2],
    pub intensity: f32,
    pub splay: f32,
    pub near: [f32; 2],
    pub near_limit: f32,
    pub far: [f32; 2],
    pub far_scale: f32,
    pub blur: f32,
    pub split: u32,
    /// Colour of the glass, 0..255, and its strength, 0..1.
    pub tint: [f32; 4],
    /// Above 0 the backdrop is lightened, below 0 darkened, by this share.
    pub adapt: f32,
}

impl Lens {
    /// Steepest a shift may fall towards the middle, per unit of the way there. Below 1 the
    /// places read stay in order, so the picture cannot fold over.
    pub const SLOPE: f32 = 0.72;

    /// Softens a table for [`draw_lens`], indexed by the square root of the place on the bevel
    /// and ending in the flat middle, so that no channel falls faster than [`Lens::SLOPE`].
    pub fn unfold(lut: &mut [[f32; 4]; LUT_STEPS + 1]) {
        for c in 0..4 {
            let (mut before, mut after) = (lut[LUT_STEPS][c], lut[LUT_STEPS][c]);
            for i in (0..LUT_STEPS).rev() {
                // Twice the lower index, so that the bound also holds between two entries.
                let most = Self::SLOPE * (2 * i) as f32 / (LUT_STEPS * LUT_STEPS) as f32;
                let fall = (lut[i][c] - before).max(0.);
                before = lut[i][c];
                if most > 0. {
                    let x = fall / most;
                    after += most * x / (1. + x * x).sqrt();
                }
                lut[i][c] = after;
            }
        }
    }

    fn is_sound(&self) -> bool {
        let lists = [&self.field[..], &self.spread, &self.normal, &self.light, &self.near, &self.far, &self.tint];
        let single = [self.depth, self.rim, self.pixel, self.intensity, self.splay, self.near_limit, self.far_scale, self.blur, self.adapt];
        // Bounds that keep every position the kernel computes a finite number.
        let sound = |v: &f32| v.abs() <= 1e9;
        lists.iter().all(|l| l.iter().all(sound)) && single.iter().all(sound) && self.depth >= 1e-6 && self.pixel >= 1e-6 && self.rim >= 0.
    }
}

/// Premultiplied RGBA pixels.
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
}

impl Picture<'_> {
    fn is_sound(&self) -> bool {
        self.width > 0 && self.height > 0 && self.width.checked_mul(self.height).and_then(|n| n.checked_mul(4)) == Some(self.data.len())
    }
}

/// Draws `near`, or `far` where the shift is too long for it, as seen through the glass into
/// `out`, multiplied with `cover`. Returns false, with `out` untouched, when a size or number does not fit.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn draw_lens(
    lens: &Lens,
    lut: &[[f32; 4]; LUT_STEPS + 1],
    cover: &[u8],
    width: usize,
    field: &Field,
    near: Picture,
    far: Option<Picture>,
    out: &mut [u8],
) -> bool {
    if width == 0
        || !cover.len().is_multiple_of(width)
        || cover.len().checked_mul(4) != Some(out.len())
        || field.cells.is_empty()
        || field.width.checked_mul(field.height) != Some(field.cells.len())
        || !near.is_sound()
        || far.is_some_and(|f| !f.is_sound())
        || !lens.is_sound()
        || lut.iter().flatten().any(|v| v.is_nan() || v.abs() > 1e3)
    {
        return false;
    }
    let (data, w, h) = far.map_or((std::ptr::null(), 0, 0), |f| (f.data.as_ptr(), f.width, f.height));
    // SAFETY: every picture, the cover and the field were checked against their sizes above.
    unsafe {
        ffi::vdk_lens(
            lens,
            lut.as_ptr(),
            cover.as_ptr(),
            width,
            cover.len() / width,
            field.cells.as_ptr(),
            field.width,
            field.height,
            near.data.as_ptr(),
            near.width,
            near.height,
            data,
            w,
            h,
            out.as_mut_ptr(),
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(n: usize, pad: usize) -> Vec<u8> {
        (0..n * n).map(|i| if (pad..n - pad).contains(&(i % n)) && (pad..n - pad).contains(&(i / n)) { 255 } else { 0 }).collect()
    }

    #[test]
    fn a_square_is_deepest_in_the_middle_and_symmetric() {
        let f = Field::build(&square(64, 8), 64, 64, 100., 0.1).unwrap();
        assert!((f.depth - 23.5).abs() < 0.6, "{}", f.depth);
        for y in 0..64 {
            for x in 0..64 {
                let (a, b) = (f.cells[y * 64 + x], f.cells[y * 64 + 63 - x]);
                assert!((a.depth - b.depth).abs() < 0.01 && (a.gx + b.gx).abs() < 0.01 && (a.gy - b.gy).abs() < 0.01, "{x} {y}");
            }
        }
    }

    #[test]
    fn the_lens_never_folds_the_picture() {
        // A wildly strong bevel, as steep at the outline as a real one.
        let mut lut = [[0f32; 4]; LUT_STEPS + 1];
        for (i, v) in lut.iter_mut().enumerate() {
            let u = i as f32 / LUT_STEPS as f32;
            *v = [8. * (1. - u).powi(2); 4];
        }
        Lens::unfold(&mut lut);
        let at = |t: f32| {
            let u = t.sqrt() * LUT_STEPS as f32;
            let i = (u as usize).min(LUT_STEPS - 1);
            lut[i][0] + (lut[i + 1][0] - lut[i][0]) * (u - i as f32)
        };
        for i in 0..10_000 {
            let (a, b) = (i as f32 / 10_000., (i + 1) as f32 / 10_000.);
            assert!(b + at(b) > a + at(a), "{a}");
        }
        assert!(at(0.) > 0.4);

        // Drawn over pictures whose red is their own x or y, what is seen stays in order:
        // squares, discs and pills, shallow and deep.
        let n = 96;
        let shapes: [&dyn Fn(f32, f32) -> bool; 4] =
            [&|x, y| x.abs().max(y.abs()) < 44., &|x, y| x.abs().max(y.abs()) < 20., &|x, y| x.hypot(y) < 40., &|x, y| (x.abs() - 28.).max(0.).hypot(y) < 16.];
        for (shape, inside) in shapes.iter().enumerate() {
            let mask: Vec<u8> = (0..n * n).map(|i| if inside((i % n) as f32 - 47.5, (i / n) as f32 - 47.5) { 255 } else { 0 }).collect();
            for depth in [8., 16., 40.] {
                let field = Field::build(&mask, n, n, depth, 0.2).unwrap();
                let lens = Lens {
                    field: [1., 0., 0., 0., 1., 0.],
                    spread: [1., 0., 0., 1.],
                    normal: [1., 0., 0., 1.],
                    depth: field.depth.min(depth),
                    pixel: 1.,
                    near_limit: 1e6,
                    ..Default::default()
                };
                for down in [false, true] {
                    let at = |i: usize| if down { (i / n) as u8 } else { (i % n) as u8 };
                    let px: Vec<u8> = (0..n * n).flat_map(|i| [at(i) * 2, 0, 0, 255]).collect();
                    let mut out = vec![0u8; n * n * 4];
                    assert!(draw_lens(&lens, &lut, &mask, n, &field, Picture { data: &px, width: n, height: n }, None, &mut out));
                    let step = if down { n } else { 1 };
                    for i in n..n * n - n {
                        if mask[i] == 255 && mask[i - step] == 255 {
                            let (a, b) = (out[(i - step) * 4], out[i * 4]);
                            assert!(b + 1 >= a, "{shape} {depth} {down} {} {}: {a} {b}", i % n, i / n);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn wrong_sizes_and_numbers_are_refused() {
        let mask = square(16, 4);
        assert!(Field::build(&mask, 16, 15, 4., 0.1).is_none());
        assert!(Field::build(&mask, 16, 16, f32::NAN, 0.1).is_none());
        assert!(Field::build(&[0; 256], 16, 16, 4., 0.1).is_none());
        assert!(Field::build(&[], 0, 0, 4., 0.1).is_none());
        let field = Field::build(&mask, 16, 16, 4., f32::NAN).unwrap();
        let (px, lut) = (vec![9u8; 1024], [[0f32; 4]; LUT_STEPS + 1]);
        let near = Picture { data: &px, width: 16, height: 16 };
        let good = Lens {
            field: [1., 0., 0., 0., 1., 0.],
            spread: [1., 0., 0., 1.],
            normal: [1., 0., 0., 1.],
            depth: 4.,
            pixel: 1.,
            near_limit: 9.,
            ..Default::default()
        };
        let mut out = vec![1u8; 1024];
        assert!(!draw_lens(&Lens { depth: f32::NAN, ..good }, &lut, &mask, 16, &field, near, None, &mut out));
        assert!(!draw_lens(&good, &lut, &mask, 16, &field, Picture { width: 17, ..near }, None, &mut out));
        assert!(!draw_lens(&good, &lut, &mask[..200], 16, &field, near, None, &mut out));
        assert!(out.iter().all(|v| *v == 1));
        assert!(draw_lens(&good, &lut, &mask, 16, &field, near, None, &mut out));
        assert_eq!((out[0], out[(8 * 16 + 8) * 4]), (0, 9));
    }
}
