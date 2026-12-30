//! Safe wrapper over the Zig kernel in `zig/`. Every function there is pure:
//! no I/O, no state, no threads, and nothing for the caller to free.

mod glass;

pub use glass::{Cell, Field, LUT_STEPS, Lens, Picture, draw_lens};

mod ffi {
    use super::{Cell, Entry, Lens, Point, RawSnap};
    use crate::Box2;

    unsafe extern "C" {
        pub fn vdk_abi_version() -> u32;
        pub fn vdk_index_len(leaves: usize) -> usize;
        pub fn vdk_index_build(boxes: *const Box2, count: usize, out: *mut Entry, out_len: usize) -> bool;
        pub fn vdk_index_query(entries: *const Entry, len: usize, leaves: usize, area: *const Box2, out: *mut u32, out_len: usize) -> usize;
        #[allow(clippy::too_many_arguments)]
        pub fn vdk_snap(
            moving: *const Box2,
            x_edges: *const f32,
            x_len: usize,
            y_edges: *const f32,
            y_len: usize,
            others: *const Box2,
            count: usize,
            threshold: f32,
            spacing: bool,
            out: *mut RawSnap,
        );
        pub fn vdk_simplify(points: *const Point, count: usize, tolerance: f32, keep: *mut u8) -> usize;
        pub fn vdk_swap_red_blue(data: *mut u8, len: usize);
        pub fn vdk_field_scratch(w: usize, h: usize) -> usize;
        #[allow(clippy::too_many_arguments)]
        pub fn vdk_field_build(mask: *const u8, w: usize, h: usize, limit: f32, smooth: f32, scratch: *mut f32, scratch_len: usize, out: *mut Cell) -> f32;
        #[allow(clippy::too_many_arguments)]
        pub fn vdk_lens(
            params: *const Lens,
            lut: *const [f32; 4],
            cover: *const u8,
            w: usize,
            h: usize,
            cells: *const Cell,
            fw: usize,
            fh: usize,
            near: *const u8,
            nw: usize,
            nh: usize,
            far: *const u8,
            rw: usize,
            rh: usize,
            out: *mut u8,
        );
    }
}

pub const ABI_VERSION: u32 = 2;

pub fn abi_version() -> u32 {
    // SAFETY: takes no arguments and touches no memory.
    unsafe { ffi::vdk_abi_version() }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Box2 {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Box2 {
    pub fn is_finite(&self) -> bool {
        self.x0.is_finite() && self.y0.is_finite() && self.x1.is_finite() && self.y1.is_finite()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Entry {
    bounds: Box2,
    id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct RawHit {
    delta: f32,
    line: f32,
    gap: f32,
    kind: u32,
    a: u32,
    b: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RawSnap {
    x: RawHit,
    y: RawHit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SnapHit {
    #[default]
    None,
    Line {
        delta: f32,
        line: f32,
        other: usize,
    },
    Spacing {
        delta: f32,
        gap: f32,
        near: usize,
        far: usize,
    },
}

impl SnapHit {
    pub fn delta(&self) -> f32 {
        match self {
            SnapHit::None => 0.,
            SnapHit::Line { delta, .. } | SnapHit::Spacing { delta, .. } => *delta,
        }
    }

    fn from_raw(h: RawHit) -> Self {
        match h.kind {
            1 => SnapHit::Line { delta: h.delta, line: h.line, other: h.a as usize },
            2 => SnapHit::Spacing { delta: h.delta, gap: h.gap, near: h.a as usize, far: h.b as usize },
            _ => SnapHit::None,
        }
    }
}

#[derive(Default)]
pub struct SpatialIndex {
    entries: Vec<Entry>,
    leaves: usize,
}

impl SpatialIndex {
    /// Boxes with a coordinate that is not finite make this return `None`.
    pub fn build(boxes: &[Box2]) -> Option<Self> {
        if boxes.len() > u32::MAX as usize / 2 || boxes.iter().any(|b| !b.is_finite()) {
            return None;
        }
        // SAFETY: pure arithmetic on the count.
        let len = unsafe { ffi::vdk_index_len(boxes.len()) };
        let mut entries = vec![Entry::default(); len];
        // SAFETY: both slices outlive the call and are passed with their lengths.
        let ok = unsafe { ffi::vdk_index_build(boxes.as_ptr(), boxes.len(), entries.as_mut_ptr(), entries.len()) };
        ok.then_some(Self { entries, leaves: boxes.len() })
    }

    pub fn len(&self) -> usize {
        self.leaves
    }

    pub fn is_empty(&self) -> bool {
        self.leaves == 0
    }

    pub fn query(&self, area: Box2) -> Vec<usize> {
        let mut out = vec![0u32; 64.min(self.leaves)];
        loop {
            // SAFETY: the kernel writes at most `out.len()` ids and only reads the entries.
            let found = unsafe { ffi::vdk_index_query(self.entries.as_ptr(), self.entries.len(), self.leaves, &area, out.as_mut_ptr(), out.len()) };
            if found <= out.len() {
                out.truncate(found);
                return out.into_iter().map(|i| i as usize).collect();
            }
            out.resize(found, 0);
        }
    }
}

pub fn snap(moving: Box2, x_edges: &[f32], y_edges: &[f32], others: &[Box2], threshold: f32, spacing: bool) -> (SnapHit, SnapHit) {
    let mut out = RawSnap::default();
    // SAFETY: every slice outlives the call and is passed with its length.
    unsafe {
        ffi::vdk_snap(&moving, x_edges.as_ptr(), x_edges.len(), y_edges.as_ptr(), y_edges.len(), others.as_ptr(), others.len(), threshold, spacing, &mut out);
    }
    (SnapHit::from_raw(out.x), SnapHit::from_raw(out.y))
}

/// Drops the points of a freehand stroke that sit within `tolerance` of the line around them.
pub fn simplify(points: &[Point], tolerance: f32) -> Vec<Point> {
    if points.len() > u32::MAX as usize {
        return points.to_vec();
    }
    let mut keep = vec![0u8; points.len()];
    // SAFETY: `keep` has one byte for each point.
    unsafe { ffi::vdk_simplify(points.as_ptr(), points.len(), tolerance, keep.as_mut_ptr()) };
    points.iter().zip(&keep).filter(|(_, k)| **k == 1).map(|(p, _)| *p).collect()
}

/// Turns RGBA pixels into the BGRA order GPUI uploads, in place.
pub fn swap_red_blue(pixels: &mut [u8]) {
    // SAFETY: the kernel stays inside the slice it is given.
    unsafe { ffi::vdk_swap_red_blue(pixels.as_mut_ptr(), pixels.len()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32, w: f32, h: f32) -> Box2 {
        Box2 { x0: x, y0: y, x1: x + w, y1: y + h }
    }

    #[test]
    fn links_the_expected_kernel() {
        assert_eq!(abi_version(), ABI_VERSION);
    }

    #[test]
    fn index_finds_the_same_boxes_as_a_scan() {
        let boxes: Vec<Box2> = (0..1000).map(|i| at((i % 40) as f32 * 30., (i / 40) as f32 * 30., 20., 20.)).collect();
        let index = SpatialIndex::build(&boxes).unwrap();
        let area = at(100., 100., 333., 222.);
        let mut got = index.query(area);
        got.sort_unstable();
        let want: Vec<usize> =
            boxes.iter().enumerate().filter(|(_, b)| b.x0 <= area.x1 && b.x1 >= area.x0 && b.y0 <= area.y1 && b.y1 >= area.y0).map(|(i, _)| i).collect();
        assert!(want.len() > 64);
        assert_eq!(got, want);
    }

    #[test]
    fn index_refuses_broken_boxes_and_accepts_none() {
        assert!(SpatialIndex::build(&[at(f32::NAN, 0., 1., 1.)]).is_none());
        let empty = SpatialIndex::build(&[]).unwrap();
        assert!(empty.query(at(0., 0., 10., 10.)).is_empty());
    }

    #[test]
    fn snap_reports_lines_and_gaps() {
        let (x, y) = snap(at(102., 300., 50., 50.), &[102., 127., 152.], &[300., 325., 350.], &[at(0., 0., 100., 100.)], 4., true);
        assert_eq!(x, SnapHit::Line { delta: -2., line: 100., other: 0 });
        assert_eq!(y, SnapHit::None);
        let row = [at(0., 0., 40., 40.), at(60., 0., 40., 40.)];
        let (x, _) = snap(at(123., 0., 40., 40.), &[], &[], &row, 6., true);
        assert_eq!(x, SnapHit::Spacing { delta: -3., gap: 20., near: 1, far: 0 });
    }

    #[test]
    fn simplify_keeps_the_ends() {
        let points: Vec<Point> = (0..100).map(|i| Point { x: i as f32, y: 0. }).collect();
        assert_eq!(simplify(&points, 0.5), vec![points[0], points[99]]);
        assert!(simplify(&[], 1.).is_empty());
    }

    #[test]
    fn swaps_channels() {
        let mut px = vec![1, 2, 3, 4, 5, 6, 7, 8];
        swap_red_blue(&mut px);
        assert_eq!(px, [3, 2, 1, 4, 7, 6, 5, 8]);
    }
}
