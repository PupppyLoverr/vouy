//! Colour looks as 33 point cubes, worked out from a few film-like steps.

use crate::kit::words;
use crate::{Asset, Kind};
use rayon::prelude::*;
use std::fmt::Write;

pub(crate) const SIZE: usize = 33;

/// Values are display values from 0 to 1.
#[derive(Clone, Copy)]
struct Grade {
    /// Stops.
    light: f64,
    /// Channel gains: warm is more red and less blue.
    warm: f64,
    /// More magenta when positive, more green when negative.
    tint: f64,
    contrast: f64,
    /// Black level and how far whites roll off.
    black: f64,
    white: f64,
    /// Colour added to dark, middle and light tones.
    dark: [f64; 3],
    mid: [f64; 3],
    bright: [f64; 3],
    sat: f64,
    /// Saturation of dark and light tones against the middle.
    dark_sat: f64,
    bright_sat: f64,
    /// Each channel leaks this much into its neighbours.
    mix: f64,
    /// Up to four hue ranges: centre and width in degrees, turn in degrees, saturation, brightness.
    hues: [[f64; 5]; 4],
    /// Share of the picture turned to grey first, with its red, green and blue weights.
    grey: f64,
    weights: [f64; 3],
}

const G: Grade = Grade {
    light: 0.0,
    warm: 0.0,
    tint: 0.0,
    contrast: 0.0,
    black: 0.0,
    white: 1.0,
    dark: [0.0; 3],
    mid: [0.0; 3],
    bright: [0.0; 3],
    sat: 1.0,
    dark_sat: 1.0,
    bright_sat: 1.0,
    mix: 0.0,
    hues: [[0.0; 5]; 4],
    grey: 0.0,
    weights: [0.2126, 0.7152, 0.0722],
};
const NONE: [f64; 5] = [0.0; 5];

struct Lut {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tags: &'static str,
    grade: Grade,
}

const fn l(id: &'static str, name: &'static str, category: &'static str, tags: &'static str, grade: Grade) -> Lut {
    Lut { id, name, category, tags, grade }
}

static LUTS: &[Lut] = &[
    l(
        "teal-orange",
        "Teal and orange",
        "Cinema",
        "blockbuster warm skin cool shadows film",
        Grade {
            contrast: 0.22,
            dark: [-0.03, 0.012, 0.03],
            bright: [0.03, 0.008, -0.03],
            sat: 1.06,
            hues: [[225.0, 55.0, -24.0, 1.15, 0.0], [120.0, 50.0, 26.0, 0.75, -0.02], [25.0, 28.0, 0.0, 1.12, 0.01], NONE],
            ..G
        },
    ),
    l(
        "teal-orange-soft",
        "Teal and orange, soft",
        "Cinema",
        "gentle warm skin cool shadows film",
        Grade {
            contrast: 0.1,
            black: 0.02,
            dark: [-0.018, 0.008, 0.02],
            bright: [0.016, 0.004, -0.016],
            hues: [[225.0, 55.0, -16.0, 1.05, 0.0], [120.0, 50.0, 16.0, 0.85, 0.0], NONE, NONE],
            ..G
        },
    ),
    l(
        "bleach-bypass",
        "Bleach bypass",
        "Cinema",
        "silver war gritty desaturated hard",
        Grade { contrast: 0.5, sat: 0.48, bright: [0.006, 0.008, 0.0], dark: [0.0, 0.003, 0.008], ..G },
    ),
    l(
        "golden-hour",
        "Golden hour",
        "Warm",
        "sunset sun summer glow",
        Grade {
            warm: 0.09,
            contrast: 0.1,
            dark: [0.014, 0.0, -0.006],
            mid: [0.02, 0.006, -0.02],
            bright: [0.035, 0.018, -0.04],
            sat: 1.1,
            hues: [[225.0, 55.0, -10.0, 0.8, 0.0], [90.0, 50.0, -14.0, 0.95, 0.0], NONE, NONE],
            ..G
        },
    ),
    l(
        "day-for-night",
        "Day for night",
        "Cinema",
        "moonlight dark blue night",
        Grade { light: -1.25, warm: -0.12, contrast: 0.18, dark: [-0.012, 0.0, 0.024], mid: [-0.025, -0.004, 0.035], sat: 0.55, white: 0.86, ..G },
    ),
    l(
        "moonlit",
        "Moonlit",
        "Cool",
        "night blue silver",
        Grade {
            light: -0.75,
            warm: -0.13,
            contrast: 0.22,
            dark: [-0.012, 0.002, 0.024],
            mid: [-0.012, 0.0, 0.018],
            bright: [-0.014, 0.008, 0.032],
            sat: 0.6,
            ..G
        },
    ),
    l("noir", "Noir", "Black and white", "monochrome hard contrast detective", Grade { grey: 1.0, weights: [0.42, 0.48, 0.1], contrast: 0.62, ..G }),
    l(
        "silver",
        "Silver",
        "Black and white",
        "monochrome soft classic portrait",
        Grade { grey: 1.0, weights: [0.36, 0.52, 0.12], contrast: 0.16, black: 0.018, dark: [-0.004, 0.0, 0.008], bright: [0.006, 0.003, 0.0], ..G },
    ),
    l(
        "red-filter",
        "Red filter",
        "Black and white",
        "monochrome dark sky landscape dramatic",
        Grade { grey: 1.0, weights: [0.92, 0.2, -0.12], contrast: 0.34, ..G },
    ),
    l(
        "sepia",
        "Sepia",
        "Black and white",
        "monochrome brown old photo",
        Grade { grey: 1.0, contrast: 0.1, black: 0.02, dark: [0.035, 0.012, -0.012], mid: [0.05, 0.012, -0.045], bright: [0.028, 0.006, -0.05], ..G },
    ),
    l(
        "pastel",
        "Pastel",
        "Soft",
        "light airy gentle wedding",
        Grade { light: 0.25, contrast: -0.2, black: 0.055, white: 0.985, dark: [0.012, 0.004, 0.016], sat: 0.8, dark_sat: 0.8, ..G },
    ),
    l(
        "dream",
        "Dream",
        "Soft",
        "pink haze gentle glow",
        Grade { light: 0.15, contrast: -0.14, black: 0.05, dark: [0.024, 0.0, 0.03], bright: [0.02, 0.0, 0.012], tint: 0.03, sat: 0.9, ..G },
    ),
    l(
        "neon-night",
        "Neon night",
        "Bold",
        "city cyber pink blue club",
        Grade {
            contrast: 0.3,
            dark: [0.004, -0.012, 0.036],
            mid: [0.018, -0.018, 0.024],
            sat: 1.3,
            hues: [[60.0, 50.0, -12.0, 0.95, 0.0], [230.0, 60.0, -14.0, 1.2, 0.02], [320.0, 50.0, 6.0, 1.25, 0.0], NONE],
            ..G
        },
    ),
    l(
        "cyber",
        "Cyber",
        "Bold",
        "green teal digital code screen",
        Grade { contrast: 0.28, dark: [-0.018, 0.018, 0.012], mid: [-0.03, 0.024, 0.0], bright: [-0.01, 0.018, 0.0], sat: 0.82, ..G },
    ),
    l(
        "vintage-fade",
        "Vintage fade",
        "Retro",
        "old seventies washed matte",
        Grade {
            contrast: -0.06,
            black: 0.07,
            white: 0.95,
            dark: [0.012, 0.012, 0.03],
            mid: [0.018, 0.006, -0.012],
            bright: [0.012, 0.012, -0.05],
            sat: 0.8,
            ..G
        },
    ),
    l(
        "seventies",
        "Seventies",
        "Retro",
        "brown yellow warm old",
        Grade {
            warm: 0.07,
            contrast: 0.04,
            black: 0.045,
            white: 0.955,
            dark: [0.02, 0.006, -0.006],
            bright: [0.018, 0.012, -0.055],
            sat: 0.88,
            hues: [[225.0, 55.0, -22.0, 0.7, 0.0], [120.0, 50.0, -20.0, 0.8, 0.0], NONE, NONE],
            ..G
        },
    ),
    l(
        "cross-process",
        "Cross process",
        "Retro",
        "slide green yellow magenta strong",
        Grade { contrast: 0.34, dark: [-0.02, -0.01, 0.05], mid: [0.0, 0.026, -0.018], bright: [0.03, 0.036, -0.07], sat: 1.18, ..G },
    ),
    l(
        "instant-photo",
        "Instant photo",
        "Retro",
        "square print faded cream",
        Grade {
            light: 0.12,
            contrast: 0.06,
            black: 0.065,
            white: 0.94,
            dark: [-0.004, 0.012, 0.026],
            bright: [0.014, 0.004, -0.04],
            sat: 0.86,
            mix: 0.04,
            ..G
        },
    ),
    l(
        "fine-grain-negative",
        "Fine grain negative",
        "Film",
        "natural portrait skin soft",
        Grade {
            contrast: 0.06,
            black: 0.022,
            white: 0.985,
            dark: [0.0, 0.006, 0.01],
            mid: [0.01, 0.0, -0.008],
            bright: [0.01, 0.006, -0.01],
            sat: 0.95,
            dark_sat: 0.85,
            bright_sat: 0.88,
            mix: 0.03,
            hues: [[120.0, 50.0, -8.0, 0.86, 0.0], NONE, NONE, NONE],
            ..G
        },
    ),
    l(
        "tungsten-negative",
        "Tungsten negative",
        "Film",
        "night street cool halogen",
        Grade {
            warm: -0.055,
            contrast: 0.14,
            black: 0.018,
            dark: [-0.008, 0.01, 0.02],
            bright: [0.02, 0.01, -0.02],
            sat: 0.98,
            mix: 0.03,
            hues: [[120.0, 50.0, 18.0, 0.85, 0.0], NONE, NONE, NONE],
            ..G
        },
    ),
    l(
        "vivid-slide",
        "Vivid slide",
        "Film",
        "saturated landscape travel",
        Grade {
            contrast: 0.34,
            sat: 1.26,
            dark: [-0.004, 0.0, 0.01],
            hues: [[215.0, 55.0, 4.0, 1.12, -0.03], [110.0, 50.0, 6.0, 1.1, -0.02], [25.0, 25.0, 0.0, 0.88, 0.0], NONE],
            ..G
        },
    ),
    l(
        "print-film",
        "Print film",
        "Film",
        "cinema projection rich blacks",
        Grade {
            contrast: 0.3,
            black: 0.012,
            white: 0.97,
            dark: [-0.012, 0.004, 0.012],
            mid: [0.006, 0.0, -0.004],
            bright: [0.014, 0.008, -0.018],
            sat: 1.05,
            dark_sat: 0.75,
            bright_sat: 0.85,
            mix: 0.03,
            hues: [[120.0, 50.0, 12.0, 0.86, -0.02], NONE, NONE, NONE],
            ..G
        },
    ),
    l(
        "documentary",
        "Documentary",
        "Clean",
        "natural neutral real",
        Grade { contrast: 0.12, sat: 0.9, dark_sat: 0.88, bright: [0.006, 0.003, -0.006], hues: [[120.0, 45.0, -6.0, 0.86, 0.0], NONE, NONE, NONE], ..G },
    ),
    l(
        "commercial-clean",
        "Commercial clean",
        "Clean",
        "bright product white crisp",
        Grade {
            light: 0.14,
            contrast: 0.14,
            sat: 1.06,
            dark_sat: 0.9,
            bright: [-0.003, 0.0, 0.006],
            hues: [[25.0, 25.0, 0.0, 0.95, 0.012], NONE, NONE, NONE],
            ..G
        },
    ),
    l(
        "skin-friendly",
        "Skin friendly",
        "Clean",
        "portrait people interview face",
        Grade { contrast: 0.06, sat: 0.97, mid: [0.007, 0.0, -0.004], hues: [[15.0, 28.0, 5.0, 0.9, 0.02], [55.0, 25.0, -7.0, 0.88, 0.0], NONE, NONE], ..G },
    ),
    l(
        "cold-north",
        "Cold north",
        "Cool",
        "winter snow blue thriller",
        Grade { warm: -0.075, contrast: 0.18, dark: [-0.012, 0.0, 0.016], sat: 0.74, hues: [[25.0, 28.0, 0.0, 1.12, 0.0], NONE, NONE, NONE], ..G },
    ),
    l(
        "forest",
        "Forest",
        "Cool",
        "green moss nature wood",
        Grade {
            contrast: 0.16,
            dark: [-0.014, 0.01, 0.006],
            mid: [-0.006, 0.006, -0.006],
            sat: 0.92,
            hues: [[100.0, 55.0, 18.0, 0.82, -0.035], [25.0, 25.0, 0.0, 1.05, 0.0], NONE, NONE],
            ..G
        },
    ),
    l(
        "desert",
        "Desert",
        "Warm",
        "sand dust heat dry",
        Grade {
            warm: 0.075,
            light: 0.06,
            contrast: 0.2,
            dark: [0.014, 0.002, -0.01],
            bright: [0.018, 0.012, -0.024],
            sat: 0.82,
            hues: [[225.0, 55.0, -20.0, 0.75, 0.0], [110.0, 50.0, -24.0, 0.7, 0.0], NONE, NONE],
            ..G
        },
    ),
    l(
        "autumn",
        "Autumn",
        "Warm",
        "leaves orange brown fall",
        Grade {
            warm: 0.045,
            contrast: 0.12,
            sat: 1.02,
            hues: [[95.0, 50.0, -46.0, 1.05, 0.0], [45.0, 30.0, -10.0, 1.12, 0.0], [225.0, 55.0, -8.0, 0.8, 0.0], NONE],
            ..G
        },
    ),
    l(
        "bronze",
        "Bronze",
        "Warm",
        "gold metal luxury rich",
        Grade { contrast: 0.3, dark: [0.008, 0.0, -0.006], mid: [0.026, 0.006, -0.026], bright: [0.022, 0.012, -0.03], sat: 0.76, ..G },
    ),
    l("matte", "Matte", "Soft", "flat faded social editorial", Grade { contrast: 0.02, black: 0.075, white: 0.965, sat: 0.88, dark: [0.0, 0.002, 0.01], ..G }),
    l(
        "rose",
        "Rose",
        "Soft",
        "pink warm romance beauty",
        Grade { light: 0.08, warm: 0.02, tint: 0.045, contrast: 0.02, black: 0.03, dark: [0.014, -0.002, 0.012], bright: [0.014, 0.0, 0.004], sat: 0.94, ..G },
    ),
];

fn hue(c: [f64; 3]) -> (f64, f64) {
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = hi - lo;
    if d < 1e-9 {
        return (0.0, 0.0);
    }
    let h = if hi == c[0] {
        (c[1] - c[2]) / d
    } else if hi == c[1] {
        2.0 + (c[2] - c[0]) / d
    } else {
        4.0 + (c[0] - c[1]) / d
    };
    ((h * 60.0).rem_euclid(360.0), d / hi)
}

fn luma(c: [f64; 3]) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Turns the hue while brightness stays.
fn turn(c: [f64; 3], degrees: f64) -> [f64; 3] {
    let y = luma(c);
    let (cb, cr) = ((c[2] - y) / 1.8556, (c[0] - y) / 1.5748);
    let (s, k) = degrees.to_radians().sin_cos();
    let (cb, cr) = (cb * k - cr * s, cr * k + cb * s);
    let (r, b) = (y + 1.5748 * cr, y + 1.8556 * cb);
    [r, (y - 0.2126 * r - 0.0722 * b) / 0.7152, b]
}

fn apply(g: &Grade, mut c: [f64; 3]) -> [f64; 3] {
    let gain = (g.light / 2.4).exp2();
    let k = [gain * (1.0 + g.warm + g.tint * 0.5), gain * (1.0 - g.tint), gain * (1.0 - g.warm + g.tint * 0.5)];
    c = std::array::from_fn(|i| c[i] * k[i]);
    if g.mix > 0.0 {
        let sum = c[0] + c[1] + c[2];
        c = c.map(|v| v * (1.0 - 3.0 * g.mix) + sum * g.mix);
    }
    if g.grey > 0.0 {
        let y = (c[0] * g.weights[0] + c[1] * g.weights[1] + c[2] * g.weights[2]).max(0.0);
        c = c.map(|v| v + (y - v) * g.grey);
    }
    let (h, s) = hue(c);
    for [centre, wide, by, sat, light] in g.hues.iter().filter(|h| h[1] > 0.0) {
        let d = ((h - centre + 540.0).rem_euclid(360.0) - 180.0).abs() / wide;
        // Greys have no real hue, so they stay out of it.
        let near = (1.0 - d).clamp(0.0, 1.0);
        let k = near * near * (3.0 - 2.0 * near) * (s * 5.0).min(1.0);
        if k > 0.0 {
            c = turn(c, by * k);
            let y = luma(c);
            c = c.map(|v| y + (v - y) * (1.0 + (sat - 1.0) * k) + light * k * s * 3.0);
        }
    }
    let y = luma(c).clamp(0.0, 1.0);
    let by_light = if y < 0.5 { g.dark_sat + (1.0 - g.dark_sat) * (y * 2.0) } else { 1.0 + (g.bright_sat - 1.0) * (y * 2.0 - 1.0) };
    c = c.map(|v| y + (v - y) * g.sat * by_light);
    // Contrast turns around middle grey and leaves black and white alone.
    const MID: f64 = 0.46;
    c = c.map(|v| {
        let v = v.max(0.0);
        if g.contrast == 0.0 || v >= 1.0 {
            return v;
        }
        let e = 1.0 + g.contrast;
        let bent = if v < MID { MID * (v / MID).powf(e) } else { 1.0 - (1.0 - MID) * ((1.0 - v) / (1.0 - MID)).powf(e) };
        // Lower contrast by the same bend would crush the ends, so it mixes toward the middle instead.
        if g.contrast > 0.0 { bent } else { v + (MID - v) * -g.contrast * 0.8 }
    });
    let y = luma(c).clamp(0.0, 1.0);
    let (d, b) = ((1.0 - y).powi(3) * (0.35 + 0.65 * (y * 6.0).min(1.0)), y.powi(2) * (1.0 - 0.6 * y.powi(6)));
    let m = 4.0 * y * (1.0 - y);
    std::array::from_fn(|i| {
        let v = c[i] + g.dark[i] * 1.6 * d + g.mid[i] * m + g.bright[i] * 1.6 * b;
        // Whites ease into the ceiling.
        let v = v.max(0.0);
        let v = if v > 0.8 { 0.8 + 0.2 * (1.0 - (-(v - 0.8) / 0.2 * 1.0).exp()) / (1.0 - (-1f64).exp()) } else { v };
        (g.black + v.min(1.0) * (g.white - g.black)).clamp(0.0, 1.0)
    })
}

/// The text of a .cube file.
pub(crate) fn cube(id: &str) -> Option<String> {
    let l = LUTS.iter().find(|l| l.id == id)?;
    let top = (SIZE - 1) as f64;
    let rows: Vec<String> = (0..SIZE * SIZE)
        .into_par_iter()
        .map(|i| {
            let (g, b) = ((i % SIZE) as f64 / top, (i / SIZE) as f64 / top);
            let mut s = String::with_capacity(SIZE * 27);
            for r in 0..SIZE {
                let c = apply(&l.grade, [r as f64 / top, g, b]);
                let _ = writeln!(s, "{:.6} {:.6} {:.6}", c[0], c[1], c[2]);
            }
            s
        })
        .collect();
    Some(format!("TITLE \"{}\"\nLUT_3D_SIZE {SIZE}\nDOMAIN_MIN 0.0 0.0 0.0\nDOMAIN_MAX 1.0 1.0 1.0\n{}", l.name, rows.concat()))
}

pub(crate) fn assets(out: &mut Vec<Asset>) {
    out.extend(LUTS.iter().map(|l| Asset {
        id: format!("lut/{}", l.id),
        kind: Kind::Lut,
        name: l.name.into(),
        category: l.category.into(),
        tags: words(l.tags),
        seconds: None,
        hit: 0.0,
        credit: crate::ours(),
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hues_turn_the_way_the_numbers_say() {
        for from in [10.0f64, 100.0, 215.0, 300.0] {
            let c = [0.0, 8.0, 4.0].map(|n: f64| {
                let k = (n + from / 30.0) % 12.0;
                0.5 - 0.25 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
            });
            assert!((hue(c).0 - from).abs() < 0.5);
            let by = (hue(turn(c, 20.0)).0 - from + 540.0).rem_euclid(360.0) - 180.0;
            assert!((8.0..35.0).contains(&by), "{from} moved by {by}");
        }
    }

    #[test]
    fn teal_and_orange_does_what_it_says() {
        let g = &LUTS[0].grade;
        assert!(hue(apply(g, [0.35, 0.5, 0.75])).0 < 210.0, "a blue sky leans to teal");
        assert!((15.0..40.0).contains(&hue(apply(g, [0.8, 0.6, 0.48])).0), "skin stays skin");
    }
}
