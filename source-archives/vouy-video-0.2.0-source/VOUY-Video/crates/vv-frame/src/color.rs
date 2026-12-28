//! Transfer curves and gamuts. Linear light uses 1.0 for reference white, which is 203 nits.

use crate::Px;

pub const REFERENCE_NITS: f32 = 203.0;

pub type Mat3 = [[f32; 3]; 3];

pub const REC709_TO_REC2020: Mat3 = [[0.627404, 0.329283, 0.043313], [0.069097, 0.919541, 0.011362], [0.016391, 0.088013, 0.895595]];
pub const REC2020_TO_REC709: Mat3 = [[1.660491, -0.587641, -0.072850], [-0.124550, 1.132900, -0.008349], [-0.018151, -0.100579, 1.118730]];
pub const P3_TO_REC709: Mat3 = [[1.224940, -0.224940, 0.0], [-0.042057, 1.042057, 0.0], [-0.019638, -0.078636, 1.098274]];

#[inline]
pub fn mul(m: &Mat3, c: [f32; 3]) -> [f32; 3] {
    [m[0][0] * c[0] + m[0][1] * c[1] + m[0][2] * c[2], m[1][0] * c[0] + m[1][1] * c[1] + m[1][2] * c[2], m[2][0] * c[0] + m[2][1] * c[1] + m[2][2] * c[2]]
}

/// Working value to linear light.
#[inline]
pub fn to_linear(v: f32) -> f32 {
    v.abs().powf(2.4).copysign(v)
}

/// Linear light to working value.
#[inline]
pub fn from_linear(v: f32) -> f32 {
    v.abs().powf(1.0 / 2.4).copysign(v)
}

/// PQ signal, 0 to 1, to nits.
pub fn pq_to_nits(v: f32) -> f32 {
    let (m1, m2, c1, c2, c3) = (0.1593017578125f64, 78.84375f64, 0.8359375f64, 18.8515625f64, 18.6875f64);
    let p = (v.clamp(0.0, 1.0) as f64).powf(1.0 / m2);
    (((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1) * 10000.0) as f32
}

pub fn nits_to_pq(n: f32) -> f32 {
    let (m1, m2, c1, c2, c3) = (0.1593017578125f64, 78.84375f64, 0.8359375f64, 18.8515625f64, 18.6875f64);
    let y = (n.clamp(0.0, 10000.0) as f64 / 10000.0).powf(m1);
    ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2) as f32
}

const HLG_A: f32 = 0.17883277;
const HLG_B: f32 = 0.28466892;
const HLG_C: f32 = 0.55991073;

/// HLG signal to scene light, 0 to 1.
pub fn hlg_to_scene(v: f32) -> f32 {
    let v = v.max(0.0);
    if v <= 0.5 { v * v / 3.0 } else { (((v - HLG_C) / HLG_A).exp() + HLG_B) / 12.0 }
}

pub fn scene_to_hlg(e: f32) -> f32 {
    let e = e.max(0.0);
    if e <= 1.0 / 12.0 { (3.0 * e).sqrt() } else { HLG_A * (12.0 * e - HLG_B).ln() + HLG_C }
}

/// HLG signal to display nits on a 1000 nit screen.
pub fn hlg_to_nits(c: [f32; 3]) -> [f32; 3] {
    let s = c.map(hlg_to_scene);
    let y = 0.2627 * s[0] + 0.6780 * s[1] + 0.0593 * s[2];
    let k = 1000.0 * y.max(1e-6).powf(0.2);
    s.map(|v| v * k)
}

pub fn nits_to_hlg(c: [f32; 3]) -> [f32; 3] {
    let y = (0.2627 * c[0] + 0.6780 * c[1] + 0.0593 * c[2]).max(1e-4) / 1000.0;
    let k = y.powf(-0.2 / 1.2) / 1000.0;
    c.map(|v| scene_to_hlg(v.max(0.0) * k))
}

/// Rolls highlights off smoothly so that `peak` (in units of reference white) lands on 1.
#[inline]
pub fn tone_map(c: [f32; 3], peak: f32) -> [f32; 3] {
    let m = c[0].max(c[1]).max(c[2]);
    const KNEE: f32 = 0.75;
    if m <= KNEE {
        return c;
    }
    let (range, x) = (1.0 - KNEE, m - KNEE);
    let top = (peak - KNEE).max(range + 1e-3);
    let a = range * range * top / (range * (top - range)).max(1e-6);
    let y = KNEE + (x * a / (x + a)).min(range);
    let k = y / m;
    c.map(|v| v * k)
}

/// Working Rec.2020 HDR pixel to an SDR working pixel, for screens and SDR exports.
#[inline]
pub fn hdr_to_sdr(p: Px) -> Px {
    if p[3] <= 0.0 {
        return p;
    }
    let c = crate::straight(p).map(to_linear);
    let c = tone_map(mul(&REC2020_TO_REC709, c).map(|v| v.max(0.0)), 1000.0 / REFERENCE_NITS);
    crate::premultiply(c.map(from_linear), p[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        assert!((nits_to_pq(100.0) - 0.508078).abs() < 1e-4);
        assert!((nits_to_pq(1000.0) - 0.751827).abs() < 1e-4);
        assert!((pq_to_nits(nits_to_pq(203.0)) - 203.0).abs() < 0.1);
        assert!((scene_to_hlg(1.0 / 12.0) - 0.5).abs() < 1e-5);
        let n = nits_to_hlg([203.0; 3])[0];
        assert!((n - 0.75).abs() < 0.005, "{n}");
        assert!((hlg_to_nits([0.75; 3])[0] - 203.0).abs() < 2.0);
    }

    #[test]
    fn gamuts_keep_white_and_invert() {
        for m in [REC709_TO_REC2020, REC2020_TO_REC709, P3_TO_REC709] {
            assert!(mul(&m, [1.0; 3]).iter().all(|v| (v - 1.0).abs() < 1e-3));
        }
        let c = mul(&REC2020_TO_REC709, mul(&REC709_TO_REC2020, [0.8, 0.3, 0.1]));
        assert!((c[0] - 0.8).abs() < 1e-3 && (c[2] - 0.1).abs() < 1e-3);
    }

    #[test]
    fn tone_map_is_smooth_and_bounded() {
        let mut last = 0.0;
        for i in 0..500 {
            let v = tone_map([i as f32 / 100.0; 3], 5.0)[0];
            assert!(v >= last && v <= 1.0001);
            last = v;
        }
        assert!(last > 0.98);
        assert_eq!(tone_map([0.5; 3], 5.0)[0], 0.5);
    }
}
