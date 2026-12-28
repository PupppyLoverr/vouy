//! The only door to `zig/geometry.zig`. The rules are in docs/zig.md.

use crate::Rect;
use std::ops::Range;

/// Boxes column by column.
pub struct Columns<'a> {
    pub x0: &'a [f64],
    pub y0: &'a [f64],
    pub x1: &'a [f64],
    pub y1: &'a [f64],
}

impl Columns<'_> {
    fn raw(&self) -> RawColumns {
        let len = self.x0.len().min(self.y0.len()).min(self.x1.len()).min(self.y1.len());
        RawColumns {
            x0: self.x0.as_ptr(),
            y0: self.y0.as_ptr(),
            x1: self.x1.as_ptr(),
            y1: self.y1.as_ptr(),
            len: len.min(u32::MAX as usize),
        }
    }
}

#[repr(C)]
struct RawColumns {
    x0: *const f64,
    y0: *const f64,
    x1: *const f64,
    y1: *const f64,
    len: usize,
}

/// The nearest line on one axis. `slot` is `u32::MAX` when nothing is near.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Near {
    pub by: f64,
    pub at: f64,
    pub slot: u32,
}

const NOTHING_NEAR: Near = Near { by: 0.0, at: 0.0, slot: u32::MAX };

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Nearest {
    pub x: Near,
    pub y: Near,
}

/// Places that push, column by column.
#[derive(Clone, Debug, Default)]
pub struct Points {
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    pub weight: Vec<f32>,
}

impl Points {
    pub fn clear(&mut self) {
        self.x.clear();
        self.y.clear();
        self.weight.clear();
    }

    pub fn add(&mut self, x: f32, y: f32, weight: f32) {
        self.x.push(x);
        self.y.push(y);
        self.weight.push(weight);
    }

    pub fn extend(&mut self, from: &Points, range: Range<usize>) {
        self.x.extend_from_slice(&from.x[range.clone()]);
        self.y.extend_from_slice(&from.y[range.clone()]);
        self.weight.extend_from_slice(&from.weight[range]);
    }
}

#[repr(C)]
struct RawPoints {
    x: *const f32,
    y: *const f32,
    weight: *const f32,
    len: usize,
}

unsafe extern "C" {
    #[cfg(test)]
    safe fn aevora_abi_version() -> u32;
    fn aevora_touching(columns: *const RawColumns, view: *const Rect, out: *mut u32) -> usize;
    fn aevora_snap(
        columns: *const RawColumns,
        moving: *const Rect,
        limit: f64,
        skip: *const u32,
        skip_len: usize,
        out: *mut Nearest,
    );
    fn aevora_push(
        from: *const RawPoints,
        x: *const f32,
        y: *const f32,
        len: usize,
        soft: f32,
        out_x: *mut f32,
        out_y: *mut f32,
    );
}

pub fn touching(columns: &Columns<'_>, view: &Rect, out: &mut Vec<u32>) {
    let columns = columns.raw();
    out.clear();
    out.reserve(columns.len);
    // SAFETY: every column holds `len` values and `out` has room for `len` slots.
    let found = unsafe { aevora_touching(&columns, view, out.as_mut_ptr()) };
    // SAFETY: Zig wrote the first `found` slots, and there is room for `len` of them.
    unsafe { out.set_len(found.min(columns.len)) };
}

/// Lines closer than `limit`. `skip` is sorted.
pub fn snap(columns: &Columns<'_>, moving: &Rect, limit: f64, skip: &[u32]) -> Nearest {
    let mut out = Nearest { x: NOTHING_NEAR, y: NOTHING_NEAR };
    // SAFETY: every column holds `len` values, `skip` is passed with its own length, and `out` is ours.
    unsafe { aevora_snap(&columns.raw(), moving, limit, skip.as_ptr(), skip.len(), &mut out) };
    out
}

/// Adds up how hard all of `from` push each place in `x` and `y` away.
pub fn push(from: &Points, x: &[f32], y: &[f32], soft: f32, out_x: &mut [f32], out_y: &mut [f32]) {
    let from = RawPoints {
        x: from.x.as_ptr(),
        y: from.y.as_ptr(),
        weight: from.weight.as_ptr(),
        len: from.x.len().min(from.y.len()).min(from.weight.len()),
    };
    let len = x.len().min(y.len()).min(out_x.len()).min(out_y.len());
    // SAFETY: both lengths are those of the shortest column, and nothing else can see the two outputs.
    unsafe { aevora_push(&from, x.as_ptr(), y.as_ptr(), len, soft, out_x.as_mut_ptr(), out_y.as_mut_ptr()) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::{self, Dice};
    use std::path::Path;
    use std::process::Command;

    #[test]
    fn both_sides_agree_on_the_version() {
        assert_eq!(aevora_abi_version(), 2);
    }

    #[test]
    fn the_zig_tests_pass() {
        let zig = std::env::var_os("ZIG").unwrap_or_else(|| "zig".into());
        let cache = Path::new(env!("OUT_DIR"));
        let run = Command::new(zig)
            .args(["test", concat!(env!("CARGO_MANIFEST_DIR"), "/zig/geometry.zig"), "--cache-dir"])
            .arg(cache.join("zig-cache"))
            .arg("--global-cache-dir")
            .arg(cache.join("zig-global-cache"))
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    }

    #[test]
    fn columns_of_different_length_are_read_up_to_the_shortest() {
        let (short, long) = ([0.0, 0.0], [5.0; 40]);
        let columns = Columns { x0: &short, y0: &long, x1: &long, y1: &long };
        let mut out = Vec::new();
        touching(&columns, &Rect::new(0.0, 0.0, 9.0, 9.0), &mut out);
        assert_eq!(out, [0, 1]);
    }

    #[test]
    fn pushes_match_plain_rust() {
        let mut dice = Dice::new(5);
        for count in (0..20).chain([100, 1000]) {
            let mut from = Points::default();
            for _ in 0..count {
                from.add(dice.around(50.0) as f32, dice.around(50.0) as f32, dice.roll() as f32 * 4.0);
            }
            let x: Vec<f32> = (0..7).map(|_| dice.around(50.0) as f32).collect();
            let y: Vec<f32> = (0..7).map(|_| dice.around(50.0) as f32).collect();
            let (mut out_x, mut out_y) = ([9.0; 7], [9.0; 7]);
            push(&from, &x, &y, 0.05, &mut out_x, &mut out_y);
            for i in 0..7 {
                let (right, down, size) = reference::push(&from, x[i], y[i], 0.05);
                let near = |a: f32, b: f32| (a - b).abs() <= size * 1e-5;
                assert!(near(out_x[i], right) && near(out_y[i], down), "{count} points, place {i}");
            }
        }
    }
}
