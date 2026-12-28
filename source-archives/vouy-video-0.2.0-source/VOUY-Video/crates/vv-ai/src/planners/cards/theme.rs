//! How a film of cards looks: two typefaces, three colours and one way for words to come in for each part.

use vv_core::Project;

/// A typeface as it is set large or small.
#[derive(Clone, Debug)]
pub(crate) struct Face {
    pub family: String,
    pub weight: f64,
    pub tracking: f64,
    pub lead: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct Theme {
    pub show: Face,
    pub text: Face,
    /// Ground, ink and accent.
    pub colours: [String; 3],
    /// How lines come in, one after the other for each part of the film.
    pub enter: [&'static str; 2],
    /// How the ground changes between parts.
    pub turns: [&'static str; 2],
}

/// The colours of one card.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tone {
    pub ground: String,
    pub ink: String,
    /// For shapes.
    pub accent: String,
    /// For words that stand out. The ink when the accent cannot be read on this ground.
    pub loud: String,
    /// For words on the accent.
    pub on: String,
}

struct Kit {
    show: (&'static str, f64, f64, f64),
    text: (&'static str, f64),
    colours: [&'static str; 3],
    enter: [&'static str; 2],
    turns: [&'static str; 2],
}

const KITS: &[Kit] = &[
    Kit { show: ("Space Grotesk", 700.0, -28.0, 1.02), text: ("Geist", 500.0), colours: ["#f1f3f4", "#14181d", "#ff4b1f"], enter: ["mask_up", "rise"], turns: ["push", "wipe"] },
    Kit { show: ("Syne", 700.0, -18.0, 1.08), text: ("Geist", 500.0), colours: ["#0e1b2c", "#f5f2ea", "#ffc247"], enter: ["rise", "mask_up"], turns: ["circle", "push"] },
    Kit { show: ("Instrument Serif", 400.0, -14.0, 1.0), text: ("Geist", 500.0), colours: ["#12352c", "#eef4e6", "#ff9a6b"], enter: ["mask_up", "blur"], turns: ["wipe", "slide"] },
    Kit { show: ("Anton", 400.0, 0.0, 1.14), text: ("Geist", 500.0), colours: ["#1b3be0", "#ffffff", "#ffe04a"], enter: ["mask_up", "slide_left"], turns: ["push", "slide"] },
    Kit { show: ("Playfair Display", 700.0, -12.0, 1.06), text: ("Geist", 500.0), colours: ["#2c1232", "#fbeef4", "#ff7d95"], enter: ["rise", "blur"], turns: ["slide", "circle"] },
    Kit { show: ("Geist", 700.0, -34.0, 1.04), text: ("Geist Mono", 500.0), colours: ["#e4e9ef", "#17212e", "#0a55d6"], enter: ["mask_up", "rise"], turns: ["wipe", "push"] },
];

#[cfg(test)]
fn count() -> usize {
    KITS.len()
}

pub(crate) fn theme(p: &Project, seed: u64) -> Theme {
    let k = &KITS[(seed % KITS.len() as u64) as usize];
    let face = |f: &str, weight, tracking, lead| Face { family: f.into(), weight, tracking, lead };
    let mut t = Theme {
        show: face(k.show.0, k.show.1, k.show.2, k.show.3),
        text: face(k.text.0, k.text.1, 0.0, 1.22),
        colours: k.colours.map(String::from),
        enter: k.enter,
        turns: k.turns,
    };
    // A brand goes before the taste of the kit.
    if let Some(b) = &p.brand {
        let c = &b.colours;
        if [&c.light, &c.dark, &c.main].into_iter().all(|c| rgb(c).is_some()) && contrast(&c.light, &c.dark) >= 4.5 {
            t.colours = [c.light.clone(), c.dark.clone(), c.main.clone()];
        }
        for (to, from) in [(&mut t.show, &b.heading), (&mut t.text, &b.body)] {
            if !from.family.trim().is_empty() {
                *to = Face { family: from.family.clone(), weight: if from.weight > 0 { from.weight as f64 } else { to.weight }, tracking: 0.0, lead: to.lead.max(1.1) };
            }
        }
    }
    t
}

impl Theme {
    /// 0 is the ground, 1 turns ground and ink around, 2 stands on the accent.
    pub fn tone(&self, which: usize) -> Tone {
        let [g, i, a] = &self.colours;
        let best = |on: &str| if contrast(g, on) >= contrast(i, on) { g } else { i };
        let (ground, ink, accent) = match which % 3 {
            0 => (g, i, a),
            1 => (i, g, a),
            _ => (a, best(a), if best(a) == g { i } else { g }),
        };
        Tone {
            ground: ground.clone(),
            ink: ink.clone(),
            accent: accent.clone(),
            loud: if contrast(accent, ground) >= 3.0 { accent } else { ink }.clone(),
            on: if contrast(g, accent) >= contrast(i, accent) { g } else { i }.clone(),
        }
    }
}

fn rgb(c: &str) -> Option<[f64; 3]> {
    let h = c.trim().strip_prefix('#').filter(|h| h.len() >= 6 && h.is_ascii())?;
    let at = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f64 / 255.0);
    Some([at(0)?, at(2)?, at(4)?])
}

/// 1 to 21, as readers of web pages know it.
pub(crate) fn contrast(a: &str, b: &str) -> f64 {
    let light = |c: &str| {
        let v = rgb(c).unwrap_or([0.0; 3]).map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
        0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
    };
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kit_can_be_read_on_every_ground() {
        for seed in 0..count() as u64 {
            let t = theme(&Project::new("x"), seed);
            for which in 0..3 {
                let c = t.tone(which);
                assert!(contrast(&c.ink, &c.ground) >= 4.5, "{seed} {which} {c:?}");
                assert!(contrast(&c.loud, &c.ground) >= 3.0, "{seed} {which} {c:?}");
                assert!(contrast(&c.on, &c.accent) >= 4.5, "{seed} {which} {c:?}");
            }
        }
    }
}
