//! Looks: stacks of colour, light and texture effects.

use crate::kit::{Stack, stack, words};
use crate::{Asset, Kind};

struct Look {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tags: &'static str,
    make: fn() -> Stack,
}

const fn l(id: &'static str, name: &'static str, category: &'static str, tags: &'static str, make: fn() -> Stack) -> Look {
    Look { id, name, category, tags, make }
}

/// Curve points as x and y pairs.
fn c(p: &[f64]) -> Vec<f64> {
    p.to_vec()
}

static LOOKS: &[Look] = &[
    l("teal-orange", "Teal and orange", "Cinema", "blockbuster film warm skin cool shadows", || {
        stack![
            color { contrast: 14.0, highlights: -14.0, vibrance: 10.0 },
            wheels { lift: [-0.035, 0.008, 0.04, 0.0], gamma: [0.02, -0.004, -0.03, 0.0], gain: [0.055, 0.015, -0.06, 0.0] },
            hue_curves {
                hue_hue: c(&[0.0, 0.5, 0.3, 0.44, 0.58, 0.46, 0.68, 0.43, 0.85, 0.5, 1.0, 0.5]),
                hue_sat: c(&[0.0, 0.55, 0.08, 0.58, 0.3, 0.36, 0.52, 0.58, 0.7, 0.5, 1.0, 0.55])
            },
            vignette { amount: 22.0 },
        ]
    }),
    l("teal-orange-night", "Teal and orange, night", "Cinema", "film street dark cool warm lamps", || {
        stack![
            color { exposure: -0.25, contrast: 20.0, blacks: -6.0, saturation: 4.0 },
            wheels { lift: [-0.05, 0.004, 0.045, 0.0], gain: [0.07, 0.01, -0.08, 0.0] },
            glow { threshold: 0.72, radius: 60.0, intensity: 0.35, tint: "#ffcf9a" },
            vignette { amount: 34.0 },
        ]
    }),
    l("bleach-bypass", "Bleach bypass", "Cinema", "silver war gritty desaturated hard", || {
        stack![
            color { contrast: 34.0, saturation: -48.0, highlights: 8.0, blacks: -8.0 },
            wheels { lift: [0.0, 0.004, 0.012, 0.0], gain: [0.01, 0.012, 0.0, 0.02] },
            film_grain { amount: 22.0, size: 1.6, color: 0.0 },
        ]
    }),
    l("noir", "Noir", "Black and white", "monochrome hard contrast detective shadow", || {
        stack![
            mono { red: 42.0, green: 48.0, blue: 10.0 },
            color { contrast: 42.0, blacks: -14.0, whites: 10.0 },
            vignette { amount: 58.0, size: 0.7 },
            film_grain { amount: 26.0, size: 1.7, color: 0.0 },
        ]
    }),
    l("silver-print", "Silver print", "Black and white", "monochrome soft classic portrait", || {
        stack![
            mono { red: 36.0, green: 52.0, blue: 12.0 },
            curves { master: c(&[0.0, 0.03, 0.25, 0.25, 0.5, 0.52, 0.75, 0.79, 1.0, 0.98]) },
            glow { threshold: 0.75, radius: 50.0, intensity: 0.22 },
            film_grain { amount: 16.0, size: 1.5, color: 0.0 },
        ]
    }),
    l("red-filter", "Red filter", "Black and white", "monochrome dark sky landscape dramatic", || {
        stack![mono { red: 118.0, green: 8.0, blue: -26.0 }, color { contrast: 24.0 }, film_grain { amount: 14.0, color: 0.0 },]
    }),
    l("silent-era", "Silent era", "Black and white", "monochrome old film dust scratches flicker", || {
        stack![
            mono { red: 22.0, green: 58.0, blue: 20.0 },
            color { contrast: 26.0 },
            tint { dark: "#120d08", light: "#f7ecd2", mix: 55.0 },
            old_film { dust: 55.0, scratches: 45.0, flicker: 45.0, weave: 40.0, fade: 25.0 },
            vignette { amount: 60.0, size: 0.68, softness: 0.5 },
        ]
    }),
    l("sepia-album", "Sepia album", "Black and white", "brown old photo memory", || {
        stack![
            mono {},
            tint { dark: "#1e120a", light: "#fbe9c8", mix: 88.0 },
            curves { master: c(&[0.0, 0.06, 0.5, 0.52, 1.0, 0.95]) },
            vignette { amount: 34.0, color: "#2a1808" },
        ]
    }),
    l("golden-hour", "Golden hour", "Warm", "sunset sun summer glow", || {
        stack![
            color { temperature: 28.0, tint: 3.0, contrast: 8.0, shadows: 14.0, vibrance: 14.0 },
            wheels { gain: [0.04, 0.012, -0.05, 0.0], lift: [0.012, 0.0, -0.008, 0.0] },
            glow { threshold: 0.62, radius: 90.0, intensity: 0.45, tint: "#ffc887" },
        ]
    }),
    l("sun-flare", "Low sun", "Warm", "sunset flare backlight summer", || {
        stack![
            color { temperature: 22.0, highlights: -10.0, blacks: 12.0 },
            light_rays { center: [0.82, 0.12], length: 0.5, threshold: 0.68, intensity: 0.55, tint: "#ffdca6" },
            lens_flare { center: [0.82, 0.14], intensity: 0.55, streak: 0.4, color: "#ffc27a" },
        ]
    }),
    l("desert-heat", "Desert heat", "Warm", "sand dust dry hot haze", || {
        stack![
            color { temperature: 24.0, contrast: 18.0, saturation: -14.0 },
            wheels { lift: [0.016, 0.004, -0.014, 0.0], gain: [0.03, 0.016, -0.03, 0.0] },
            heat_haze { amount: 3.0, speed: 0.8, height: 0.5 },
            fog { color: "#e8c893", density: 0.14, height: 0.55, speed: 0.2 },
        ]
    }),
    l("autumn", "Autumn", "Warm", "leaves orange brown fall forest", || {
        stack![
            color { temperature: 20.0, contrast: 12.0 },
            hue_curves {
                hue_hue: c(&[0.0, 0.5, 0.12, 0.46, 0.25, 0.34, 0.38, 0.34, 0.52, 0.48, 1.0, 0.5]),
                hue_sat: c(&[0.0, 0.54, 0.1, 0.64, 0.25, 0.58, 0.6, 0.34, 1.0, 0.54])
            },
        ]
    }),
    l("candle", "Candlelight", "Warm", "dinner room evening cosy", || {
        stack![
            color { temperature: 34.0, exposure: -0.15, contrast: 10.0, highlights: -12.0 },
            wheels { gamma: [0.03, 0.0, -0.03, 0.0] },
            glow { threshold: 0.6, radius: 80.0, intensity: 0.4, tint: "#ffb066" },
            vignette { amount: 44.0, color: "#1a0a02" },
        ]
    }),
    l("day-for-night", "Day for night", "Cool", "moonlight dark blue night", || {
        stack![
            color { exposure: -1.7, temperature: -42.0, contrast: 14.0, saturation: -42.0, highlights: -34.0 },
            wheels { gamma: [-0.03, 0.0, 0.05, 0.0], lift: [-0.01, 0.0, 0.018, 0.0] },
            vignette { amount: 46.0, size: 0.66 },
        ]
    }),
    l("moonlit", "Moonlit", "Cool", "night blue silver mist", || {
        stack![
            color { exposure: -1.0, temperature: -46.0, saturation: -38.0, contrast: 18.0 },
            wheels { gamma: [-0.02, 0.0, 0.03, 0.0] },
            glow { threshold: 0.6, radius: 70.0, intensity: 0.4, tint: "#bcd4ff" },
            vignette { amount: 38.0 },
        ]
    }),
    l("cold-north", "Cold north", "Cool", "winter snow blue thriller crime", || {
        stack![color { temperature: -24.0, tint: -3.0, contrast: 16.0, saturation: -26.0 }, wheels { lift: [-0.014, 0.002, 0.018, 0.0] },]
    }),
    l("deep-water", "Deep water", "Cool", "sea blue green underwater", || {
        stack![
            color { temperature: -34.0, tint: -14.0, contrast: 8.0, highlights: -20.0 },
            wheels { gain: [-0.12, 0.02, 0.05, 0.0], lift: [-0.02, 0.008, 0.024, 0.0] },
            turbulence { amount: 5.0, scale: 5.0, speed: 0.5 },
            light_rays { center: [0.5, 0.0], length: 0.7, threshold: 0.6, intensity: 0.4, tint: "#b8f4ff" },
        ]
    }),
    l("overcast", "Overcast", "Cool", "grey cloud quiet soft melancholy", || {
        stack![color { temperature: -9.0, contrast: -8.0, saturation: -24.0, highlights: -12.0 }, curves { master: c(&[0.0, 0.035, 0.5, 0.5, 1.0, 0.97]) },]
    }),
    l("fine-grain-negative", "Fine grain negative", "Film", "natural portrait skin soft stock", || {
        stack![
            curves {
                master: c(&[0.0, 0.025, 0.22, 0.21, 0.5, 0.52, 0.78, 0.82, 1.0, 0.985]),
                blue: c(&[0.0, 0.015, 0.5, 0.49, 1.0, 0.97]),
                red: c(&[0.0, 0.0, 0.5, 0.508, 1.0, 1.0])
            },
            color { saturation: -4.0, highlights: -8.0 },
            film_grain { amount: 9.0, size: 1.2, color: 24.0 },
        ]
    }),
    l("warm-film", "Warm film", "Film", "cosy natural golden skin stock", || {
        stack![
            color { temperature: 12.0, contrast: 8.0, highlights: -12.0, vibrance: 6.0 },
            curves { master: c(&[0.0, 0.03, 0.24, 0.23, 0.5, 0.52, 0.8, 0.83, 1.0, 0.975]), blue: c(&[0.0, 0.012, 0.5, 0.48, 1.0, 0.94]) },
            glow { threshold: 0.74, radius: 44.0, intensity: 0.22, tint: "#ffc79a" },
            film_grain { amount: 12.0, size: 1.4, color: 24.0 },
        ]
    }),
    l("fast-negative", "Fast negative", "Film", "grainy night street high speed stock", || {
        stack![
            curves { master: c(&[0.0, 0.04, 0.25, 0.23, 0.5, 0.52, 1.0, 0.98]), green: c(&[0.0, 0.01, 1.0, 1.0]), blue: c(&[0.0, 0.03, 0.5, 0.49, 1.0, 0.94]) },
            color { saturation: -6.0, contrast: 6.0 },
            glow { threshold: 0.78, radius: 34.0, intensity: 0.3, tint: "#ffb08a" },
            film_grain { amount: 38.0, size: 2.0, color: 38.0 },
        ]
    }),
    l("tungsten-negative", "Tungsten negative", "Film", "night street cool halogen halation stock", || {
        stack![
            color { temperature: -12.0, contrast: 12.0, vibrance: 6.0 },
            wheels { lift: [-0.012, 0.01, 0.022, 0.0], gain: [0.02, 0.006, -0.02, 0.0] },
            glow { threshold: 0.7, radius: 46.0, intensity: 0.5, tint: "#ff6a4a" },
            film_grain { amount: 18.0, size: 1.5, color: 30.0 },
        ]
    }),
    l("vivid-slide", "Vivid slide", "Film", "saturated landscape travel reversal stock", || {
        stack![color { contrast: 26.0, saturation: 14.0, vibrance: 16.0, blacks: -6.0 }, film_grain { amount: 6.0, size: 1.0 },]
    }),
    l("print-film", "Print film", "Film", "cinema projection rich blacks stock", || {
        stack![
            curves {
                master: c(&[0.0, 0.01, 0.2, 0.145, 0.5, 0.5, 0.8, 0.855, 1.0, 0.975]),
                red: c(&[0.0, 0.0, 0.25, 0.24, 0.75, 0.76, 1.0, 1.0]),
                blue: c(&[0.0, 0.012, 0.25, 0.258, 0.75, 0.738, 1.0, 0.98])
            },
            hue_curves { hue_sat: c(&[0.0, 0.52, 0.3, 0.42, 0.6, 0.5, 1.0, 0.52]), luma_sat: c(&[0.0, 0.36, 0.3, 0.5, 0.7, 0.5, 1.0, 0.36]) },
            film_grain { amount: 10.0, size: 1.3, color: 20.0 },
        ]
    }),
    l("small-gauge", "Small gauge home film", "Film", "old family holiday 8 mm amateur weave", || {
        stack![
            color { temperature: 16.0, contrast: 16.0, saturation: 8.0 },
            curves { master: c(&[0.0, 0.05, 0.5, 0.53, 1.0, 0.96]), blue: c(&[0.0, 0.03, 0.5, 0.46, 1.0, 0.88]) },
            gaussian_blur { radius: 1.6 },
            old_film { dust: 28.0, scratches: 14.0, flicker: 26.0, weave: 46.0, fade: 10.0 },
            film_grain { amount: 46.0, size: 2.6, color: 40.0 },
            vignette { amount: 46.0, size: 0.72, softness: 0.4 },
        ]
    }),
    l("vintage-fade", "Vintage fade", "Retro", "old seventies washed matte", || {
        stack![
            curves { master: c(&[0.0, 0.1, 0.25, 0.28, 0.5, 0.52, 1.0, 0.93]), blue: c(&[0.0, 0.05, 0.5, 0.48, 1.0, 0.88]) },
            color { saturation: -18.0, temperature: 8.0 },
            film_grain { amount: 16.0 },
        ]
    }),
    l("seventies", "Seventies", "Retro", "brown yellow warm old television", || {
        stack![
            color { temperature: 22.0, tint: -4.0, saturation: -8.0 },
            curves { master: c(&[0.0, 0.06, 0.5, 0.52, 1.0, 0.95]), blue: c(&[0.0, 0.02, 0.5, 0.45, 1.0, 0.84]) },
            glow { threshold: 0.65, radius: 70.0, intensity: 0.3, tint: "#ffd9a0" },
            film_grain { amount: 24.0, size: 1.9 },
        ]
    }),
    l("cross-process", "Cross process", "Retro", "slide green yellow magenta strong", || {
        stack![
            curves {
                red: c(&[0.0, 0.0, 0.25, 0.18, 0.75, 0.84, 1.0, 1.0]),
                green: c(&[0.0, 0.0, 0.25, 0.22, 0.75, 0.82, 1.0, 1.0]),
                blue: c(&[0.0, 0.14, 0.5, 0.5, 1.0, 0.82])
            },
            color { contrast: 8.0, saturation: 10.0 },
        ]
    }),
    l("instant-photo", "Instant photo", "Retro", "square print faded cream nostalgia", || {
        stack![
            curves { master: c(&[0.0, 0.09, 0.5, 0.56, 1.0, 0.93]), green: c(&[0.0, 0.015, 1.0, 0.99]), blue: c(&[0.0, 0.05, 0.5, 0.49, 1.0, 0.9]) },
            color { saturation: -12.0 },
            gaussian_blur { radius: 0.8 },
            vignette { amount: 24.0, color: "#20180f" },
        ]
    }),
    l("vhs", "Video tape", "Retro", "vhs eighties nineties camcorder tape", || {
        stack![color { contrast: 8.0, saturation: 14.0 }, vhs { amount: 55.0, tracking: 24.0, bleed: 62.0, scanlines: 34.0 },]
    }),
    l("vhs-worn", "Worn video tape", "Retro", "vhs damaged tracking horror tape", || {
        stack![
            color { contrast: 16.0, saturation: -12.0, blacks: 10.0 },
            vhs { amount: 92.0, tracking: 78.0, bleed: 80.0, scanlines: 50.0 },
            vignette { amount: 40.0 },
        ]
    }),
    l("tube-television", "Tube television", "Retro", "crt screen monitor scanlines", || {
        stack![color { contrast: 10.0, saturation: 12.0 }, crt { curve: 0.18, scanlines: 55.0, mask: 34.0, glow: 42.0 },]
    }),
    l("light-leaks", "Light leaks", "Retro", "film warm orange leak summer indie", || {
        stack![
            curves { master: c(&[0.0, 0.05, 0.5, 0.52, 1.0, 0.97]) },
            color { temperature: 10.0, saturation: -4.0 },
            light_leak { intensity: 0.75, speed: 0.5 },
            film_grain { amount: 14.0 },
        ]
    }),
    l("dream", "Dream", "Soft", "haze pink gentle glow memory", || {
        stack![
            color { exposure: 0.15, contrast: -14.0, tint: 6.0, saturation: -6.0 },
            glow { threshold: 0.42, radius: 130.0, intensity: 0.65, tint: "#ffe3f0" },
            curves { master: c(&[0.0, 0.05, 0.5, 0.53, 1.0, 0.98]) },
        ]
    }),
    l("pastel", "Pastel", "Soft", "light airy gentle spring", || {
        stack![
            color { exposure: 0.2, contrast: -22.0, shadows: 30.0, saturation: -16.0, vibrance: 10.0 },
            curves { master: c(&[0.0, 0.09, 0.5, 0.56, 1.0, 0.98]), blue: c(&[0.0, 0.02, 1.0, 1.0]) },
        ]
    }),
    l("wedding", "Bright and airy", "Soft", "wedding light white romance clean", || {
        stack![
            color { exposure: 0.22, highlights: -16.0, shadows: 28.0, contrast: -6.0, temperature: 5.0, saturation: -8.0 },
            glow { threshold: 0.66, radius: 100.0, intensity: 0.28, tint: "#fff4e6" },
        ]
    }),
    l("matte", "Matte", "Soft", "flat faded social editorial", || {
        stack![curves { master: c(&[0.0, 0.09, 0.25, 0.26, 0.6, 0.62, 1.0, 0.95]) }, color { saturation: -12.0 },]
    }),
    l("mist", "Morning mist", "Soft", "fog haze quiet landscape", || {
        stack![color { contrast: -12.0, saturation: -18.0, temperature: -5.0 }, fog { color: "#dbe4ea", density: 0.42, height: 0.72, speed: 0.25, scale: 2.6 },]
    }),
    l("neon-night", "Neon night", "Bold", "city cyber pink blue club", || {
        stack![
            color { contrast: 20.0, vibrance: 34.0, blacks: -6.0 },
            wheels { lift: [0.01, -0.016, 0.05, 0.0], gain: [0.05, -0.03, 0.05, 0.0] },
            glow { threshold: 0.55, radius: 70.0, intensity: 0.8, tint: "#ff9ae8" },
            chromatic { amount: 3.0 },
        ]
    }),
    l("cyber", "Cyber", "Bold", "green teal digital code screen hacker", || {
        stack![
            color { contrast: 22.0, saturation: -24.0 },
            wheels { lift: [-0.02, 0.022, 0.012, 0.0], gamma: [-0.04, 0.04, 0.0, 0.0] },
            glow { threshold: 0.6, radius: 50.0, intensity: 0.45, tint: "#9affd8" },
            crt { curve: 0.0, scanlines: 24.0, mask: 8.0, glow: 14.0 },
        ]
    }),
    l("duotone-blue", "Two tones, blue and peach", "Bold", "duotone poster graphic music", || {
        stack![color { contrast: 20.0 }, tint { dark: "#151a5e", light: "#ffcdb2", mix: 100.0 },]
    }),
    l("duotone-green", "Two tones, green and lime", "Bold", "duotone poster graphic music", || {
        stack![color { contrast: 24.0 }, tint { dark: "#06281f", light: "#e6ff8a", mix: 100.0 },]
    }),
    l("newsprint", "Newsprint", "Bold", "halftone paper comic dots print", || {
        stack![color { contrast: 18.0 }, halftone { size: 9.0, angle: 45.0, mode: "mono", ink: "#17150f", paper: "#f1eadb" },]
    }),
    l("comic", "Comic", "Bold", "cartoon ink poster drawing", || {
        stack![color { contrast: 14.0, saturation: 24.0 }, cartoon { levels: 6.0, lines: 1.4, smooth: 5.0 },]
    }),
    l("action", "Hard action", "Bold", "sport trailer gritty sharp contrast", || {
        stack![
            color { contrast: 30.0, saturation: -14.0, shadows: 10.0 },
            sharpen { amount: 90.0, radius: 1.8 },
            wheels { lift: [-0.012, 0.0, 0.016, 0.0], gain: [0.02, 0.008, -0.02, 0.0] },
            vignette { amount: 36.0 },
        ]
    }),
    l("signal-fault", "Signal fault", "Bold", "glitch digital broken horror", || {
        stack![
            color { contrast: 12.0, saturation: -18.0 },
            glitch { amount: 38.0, speed: 5.0, split: 12.0 },
            chromatic { amount: 5.0, radial: false },
            film_grain { amount: 28.0, size: 1.2, color: 0.0 },
        ]
    }),
    l("clean-commercial", "Clean commercial", "Clean", "bright product white crisp advert", || {
        stack![color { exposure: 0.1, contrast: 12.0, highlights: -14.0, shadows: 16.0, vibrance: 14.0, whites: 6.0 }, sharpen { amount: 32.0, radius: 1.2 },]
    }),
    l("skin-friendly", "Kind to skin", "Clean", "portrait people interview face natural", || {
        stack![
            color { contrast: 5.0, highlights: -12.0, shadows: 10.0, vibrance: 6.0 },
            qualifier { target: "#c88a6a", hue_range: 32.0, softness: 0.5, saturation: -8.0, exposure: 0.08 },
        ]
    }),
    l("documentary", "Documentary", "Clean", "natural neutral real", || {
        stack![color { contrast: 10.0, saturation: -8.0, highlights: -8.0 }, film_grain { amount: 7.0, size: 1.2, color: 10.0 },]
    }),
    l("food", "Food", "Clean", "cooking warm fresh kitchen restaurant", || {
        stack![
            color { temperature: 8.0, contrast: 10.0, vibrance: 22.0, shadows: 10.0 },
            hue_curves { hue_sat: c(&[0.0, 0.58, 0.12, 0.58, 0.33, 0.55, 0.6, 0.42, 1.0, 0.58]) },
            vignette { amount: 16.0 },
        ]
    }),
    l("product-dark", "Product on black", "Clean", "luxury dark studio reveal", || {
        stack![
            color { contrast: 24.0, blacks: -16.0, saturation: -6.0 },
            spotlight { size: 0.42, softness: 0.6, dim: 0.62, gain: 0.12 },
            sharpen { amount: 40.0, radius: 1.4 },
        ]
    }),
    l("miniature", "Miniature", "Clean", "tilt shift toy model city", || {
        stack![color { contrast: 12.0, vibrance: 34.0 }, tilt_shift { radius: 26.0, center: 0.55, width: 0.2, softness: 0.3 },]
    }),
];

pub(crate) fn assets(out: &mut Vec<Asset>) {
    out.extend(LOOKS.iter().map(|l| Asset {
        id: format!("look/{}", l.id),
        kind: Kind::Look,
        name: l.name.into(),
        category: l.category.into(),
        tags: words(l.tags),
        seconds: None,
        hit: 0.0,
        credit: crate::ours(),
    }));
}

pub(crate) fn look(id: &str) -> Option<Stack> {
    let id = id.strip_prefix("look/")?;
    LOOKS.iter().find(|l| l.id == id).map(|l| (l.make)())
}
