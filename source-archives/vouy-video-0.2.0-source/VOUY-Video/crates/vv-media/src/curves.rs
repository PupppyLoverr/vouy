//! Tables that turn file colours into working colours and back. Numbers for matrices, curves and
//! primaries are the ones from ITU-T H.273, which FFmpeg uses too.

use std::sync::{Arc, LazyLock};
use vv_core::ColorMode;
use vv_frame::color::{self, Mat3, REFERENCE_NITS};

pub const PRI_709: i32 = 1;
pub const PRI_2020: i32 = 9;
pub const TRC_709: i32 = 1;
pub const TRC_SRGB: i32 = 13;
pub const TRC_PQ: i32 = 16;
pub const TRC_HLG: i32 = 18;
pub const MAT_RGB: i32 = 0;
pub const MAT_709: i32 = 1;
pub const MAT_601: i32 = 5;
pub const MAT_2020: i32 = 9;
const TRC_LINEAR: i32 = 8;
const UNSET: i32 = 2;

const LUMA_2020: [f32; 3] = [0.2627, 0.6780, 0.0593];
/// Screens for HDR grading reach about this level.
const SCREEN_PEAK: f32 = 1000.0 / REFERENCE_NITS;

/// Red and blue shares of brightness for a YUV matrix.
pub fn luma_shares(matrix: i32) -> (f32, f32) {
    match matrix {
        4 => (0.30, 0.11),
        5 | 6 => (0.299, 0.114),
        7 => (0.212, 0.087),
        9 | 10 | 14 => (0.2627, 0.0593),
        _ => (0.2126, 0.0722),
    }
}

/// Fills in what a file does not say, the way players do.
pub fn guess_matrix(matrix: i32, primaries: i32, transfer: i32, w: i32, h: i32) -> i32 {
    match matrix {
        MAT_RGB | UNSET | 3 if primaries == PRI_2020 || matches!(transfer, TRC_PQ | TRC_HLG) => MAT_2020,
        MAT_RGB | UNSET | 3 if h.min(w) <= 576 && h.max(w) <= 1024 => MAT_601,
        MAT_RGB | UNSET | 3 => MAT_709,
        m => m,
    }
}

/// Values for inputs from 0 to 1, evenly spaced.
pub struct Even(Vec<f32>);

const EVEN: usize = 4096;

impl Even {
    pub fn new(f: impl Fn(f32) -> f32) -> Self {
        let mut t: Vec<f32> = (0..=EVEN).map(|i| f(i as f32 / EVEN as f32)).collect();
        t.push(t[EVEN]);
        Even(t)
    }

    #[inline(always)]
    pub fn at(&self, v: f32) -> f32 {
        let x = v.clamp(0.0, 1.0) * EVEN as f32;
        let i = (x as usize).min(EVEN);
        let (a, b) = (self.0[i], self.0[i + 1]);
        a + (b - a) * (x - i as f32)
    }
}

/// Values for inputs from 2^-20 to 2^8 with the same relative step everywhere, for steep power curves.
pub struct Octaves(Vec<f32>);

const PER_OCTAVE_BITS: u32 = 8;
const DROP: u32 = 23 - PER_OCTAVE_BITS;
const FIRST: usize = (127 - 20) << PER_OCTAVE_BITS;
const COUNT: usize = 28 << PER_OCTAVE_BITS;

impl Octaves {
    pub fn new(f: impl Fn(f32) -> f32) -> Self {
        Octaves((0..=COUNT).map(|i| f(f32::from_bits(((i + FIRST) as u32) << DROP))).collect())
    }

    /// 0 for inputs that are not positive.
    #[inline(always)]
    pub fn at(&self, v: f32) -> f32 {
        let bits = v.to_bits();
        let i = (bits >> DROP) as usize;
        if v.is_nan() || v <= 0.0 {
            return 0.0;
        }
        if i < FIRST {
            return self.0[0] * v * (1 << 20) as f32;
        }
        let i = i - FIRST;
        if i >= COUNT {
            return self.0[COUNT];
        }
        let (a, b) = (self.0[i], self.0[i + 1]);
        a + (b - a) * ((bits & ((1 << DROP) - 1)) as f32 / (1 << DROP) as f32)
    }
}

static FROM_LINEAR: LazyLock<Octaves> = LazyLock::new(|| Octaves::new(color::from_linear));
static TO_LINEAR: LazyLock<Octaves> = LazyLock::new(|| Octaves::new(color::to_linear));
static PQ_IN: LazyLock<Even> = LazyLock::new(|| Even::new(|v| color::pq_to_nits(v) / REFERENCE_NITS));
static PQ_WORKING: LazyLock<Even> = LazyLock::new(|| Even::new(|v| color::from_linear(color::pq_to_nits(v) / REFERENCE_NITS)));
static HLG_IN: LazyLock<Even> = LazyLock::new(|| Even::new(color::hlg_to_scene));
/// Screen light per unit of scene light on a 1000 nit screen, in units of reference white.
static HLG_GAIN: LazyLock<Octaves> = LazyLock::new(|| Octaves::new(|y| SCREEN_PEAK * y.powf(0.2)));
static SDR_IN: LazyLock<Even> = LazyLock::new(|| Even::new(color::to_linear));

enum Curve {
    /// Already linear, 1.0 is white.
    None,
    Table(&'static Even),
    Hlg,
}

pub struct Steps {
    curve: Curve,
    gamut: Option<Mat3>,
    tone: bool,
    clip: bool,
}

/// From file values, 0 to 1 per channel, to working values.
pub enum ToWorking {
    /// Working values as they are.
    Same,
    /// One table for every channel.
    Table(&'static Even),
    Steps(Steps),
}

fn product(a: &Mat3, b: &Mat3) -> Mat3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

impl ToWorking {
    /// `linear` marks float pictures, which hold light instead of display values unless they say otherwise.
    pub fn choose(transfer: i32, primaries: i32, linear: bool, mode: ColorMode) -> Arc<ToWorking> {
        let hdr_out = mode != ColorMode::Rec709;
        let hdr_in = matches!(transfer, TRC_PQ | TRC_HLG);
        let linear = transfer == TRC_LINEAR || (linear && transfer == UNSET);
        let wide = primaries == PRI_2020 || (hdr_in && primaries == UNSET);
        let p3 = matches!(primaries, 11 | 12);
        let gamut = match (wide, p3, hdr_out) {
            (true, _, true) | (false, false, false) => None,
            (true, _, false) => Some(color::REC2020_TO_REC709),
            (_, true, false) => Some(color::P3_TO_REC709),
            (_, true, true) => Some(product(&color::REC709_TO_REC2020, &color::P3_TO_REC709)),
            _ => Some(color::REC709_TO_REC2020),
        };
        let curve = match transfer {
            _ if linear => Curve::None,
            TRC_PQ => Curve::Table(&PQ_IN),
            TRC_HLG => Curve::Hlg,
            _ if gamut.is_none() => return Arc::new(ToWorking::Same),
            _ => Curve::Table(&SDR_IN),
        };
        if transfer == TRC_PQ && gamut.is_none() && hdr_out {
            return Arc::new(ToWorking::Table(&PQ_WORKING));
        }
        Arc::new(ToWorking::Steps(Steps { curve, gamut, tone: hdr_in && !hdr_out, clip: !hdr_out }))
    }

    pub fn is_same(&self) -> bool {
        matches!(self, ToWorking::Same)
    }

    #[inline]
    pub fn at(&self, c: [f32; 3]) -> [f32; 3] {
        match self {
            ToWorking::Same => c.map(|v| v.clamp(0.0, 1.0)),
            ToWorking::Table(t) => c.map(|v| t.at(v)),
            ToWorking::Steps(s) => s.at(c),
        }
    }
}

impl Steps {
    #[inline]
    fn at(&self, c: [f32; 3]) -> [f32; 3] {
        let mut c = match self.curve {
            Curve::None => c,
            Curve::Table(t) => c.map(|v| t.at(v)),
            Curve::Hlg => {
                let s = c.map(|v| HLG_IN.at(v));
                let k = HLG_GAIN.at((LUMA_2020[0] * s[0] + LUMA_2020[1] * s[1] + LUMA_2020[2] * s[2]).max(1e-6));
                s.map(|v| v * k)
            }
        };
        if let Some(m) = &self.gamut {
            c = color::mul(m, c).map(|v| v.max(0.0));
        }
        if self.tone {
            c = color::tone_map(c, SCREEN_PEAK);
        }
        let c = c.map(|v| FROM_LINEAR.at(v));
        if self.clip { c.map(|v| v.min(1.0)) } else { c }
    }
}

static PQ_OUT: LazyLock<Octaves> = LazyLock::new(|| Octaves::new(|v| color::nits_to_pq(color::to_linear(v) * REFERENCE_NITS)));
static HLG_OUT: LazyLock<Octaves> = LazyLock::new(|| Octaves::new(color::scene_to_hlg));
/// Scene light per nit for a given brightness, as a part of the 1000 nit screen.
static HLG_UNGAIN: LazyLock<Octaves> = LazyLock::new(|| Octaves::new(|y| y.powf(-0.2 / 1.2) / 1000.0));

/// From working values to file values, 0 to 1 per channel.
#[inline]
pub fn from_working(c: [f32; 3], mode: ColorMode) -> [f32; 3] {
    match mode {
        ColorMode::Rec709 => c,
        ColorMode::Hdr10 => c.map(|v| PQ_OUT.at(v)),
        ColorMode::Hlg => {
            let n = c.map(|v| TO_LINEAR.at(v) * REFERENCE_NITS);
            let y = LUMA_2020[0] * n[0] + LUMA_2020[1] * n[1] + LUMA_2020[2] * n[2];
            let k = HLG_UNGAIN.at((y / 1000.0).max(1e-7));
            n.map(|v| HLG_OUT.at(v * k).min(1.0))
        }
    }
}

/// Working value to nits.
#[inline]
pub fn nits(v: f32) -> f32 {
    TO_LINEAR.at(v) * REFERENCE_NITS
}

/// Primaries of a simple RGB colour profile: 12 for Display P3, 9 for Rec.2020, 1 for the rest.
pub fn icc_primaries(icc: &[u8]) -> Option<i32> {
    let word = |at: usize| Some(u32::from_be_bytes(icc.get(at..at + 4)?.try_into().ok()?));
    let fixed = |at: usize| Some(word(at)? as i32 as f64 / 65536.0);
    let count = word(128)?.min(200) as usize;
    let xy = |name: &[u8; 4]| {
        let entry = (0..count).map(|i| 132 + i * 12).find(|e| icc.get(*e..e + 4) == Some(name))?;
        let at = word(entry + 4)? as usize;
        let (x, y, z) = (fixed(at.checked_add(8)?)?, fixed(at + 12)?, fixed(at + 16)?);
        let sum = x + y + z;
        (sum > 0.0).then_some([x / sum, y / sum])
    };
    let (r, g) = (xy(b"rXYZ")?, xy(b"gXYZ")?);
    // Colourants are stored for a D50 white.
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 0.012 && (a[1] - b[1]).abs() < 0.012;
    Some(if near(r, [0.6814, 0.3188]) && near(g, [0.2847, 0.6750]) {
        12
    } else if near(r, [0.7089, 0.2920]) && near(g, [0.1906, 0.7756]) {
        PRI_2020
    } else {
        PRI_709
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_follow_the_exact_curves() {
        for i in 1..2000 {
            let v = i as f32 / 400.0;
            assert!((FROM_LINEAR.at(v) - color::from_linear(v)).abs() < 2e-5, "{v}");
            assert!((PQ_OUT.at(v.min(5.0)) - color::nits_to_pq(color::to_linear(v.min(5.0)) * 203.0)).abs() < 2e-5, "{v}");
            let u = i as f32 / 2000.0;
            assert!((PQ_WORKING.at(u) - color::from_linear(color::pq_to_nits(u) / 203.0)).abs() < 1e-4, "{u}");
        }
        assert_eq!(FROM_LINEAR.at(0.0), 0.0);
        assert_eq!(FROM_LINEAR.at(-1.0), 0.0);
        assert!(FROM_LINEAR.at(1e-9) < 0.004);
        assert!(FROM_LINEAR.at(f32::INFINITY).is_finite());
        assert_eq!(FROM_LINEAR.at(f32::NAN), 0.0);
    }

    #[test]
    fn hdr_round_trips() {
        for mode in [ColorMode::Hdr10, ColorMode::Hlg] {
            let back = ToWorking::choose(if mode == ColorMode::Hdr10 { TRC_PQ } else { TRC_HLG }, PRI_2020, false, mode);
            for c in [[0.02f32, 0.03, 0.01], [0.2, 0.5, 0.7], [1.0, 1.0, 1.0], [1.8, 1.2, 0.4], [1.9, 1.9, 1.9]] {
                let r = back.at(from_working(c, mode));
                for k in 0..3 {
                    assert!((r[k] - c[k]).abs() < 0.004, "{mode:?} {c:?} {r:?}");
                }
            }
        }
    }

    #[test]
    fn matches_the_frame_crate() {
        let pq = ToWorking::choose(TRC_PQ, PRI_2020, false, ColorMode::Rec709);
        for c in [[0.3f32, 0.4, 0.5], [0.58, 0.58, 0.58], [0.75, 0.6, 0.2]] {
            let w = c.map(|v| color::from_linear(color::pq_to_nits(v) / 203.0));
            let e = color::hdr_to_sdr([w[0], w[1], w[2], 1.0]);
            let g = pq.at(c);
            assert!((0..3).all(|k| (g[k] - e[k].min(1.0)).abs() < 2e-3), "{g:?} {e:?}");
        }
        let hlg = ToWorking::choose(TRC_HLG, PRI_2020, false, ColorMode::Hlg);
        let white = hlg.at([0.75; 3]);
        assert!((white[0] - 1.0).abs() < 0.01, "{white:?}");
    }

    #[test]
    fn sdr_white_stays_reference_white() {
        let up = ToWorking::choose(TRC_709, PRI_709, false, ColorMode::Hdr10);
        assert!(up.at([1.0; 3]).iter().all(|v| (v - 1.0).abs() < 1e-3));
        assert!(ToWorking::choose(TRC_709, PRI_709, false, ColorMode::Rec709).is_same());
        assert!(ToWorking::choose(UNSET, UNSET, false, ColorMode::Rec709).is_same());
    }
}
