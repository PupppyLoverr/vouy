//! The colours of vo.uy, computed the way `app/src/theme.rs` computes them.

use gpui::{App, BoxShadow, Global, Hsla, Rgba, WindowAppearance, hsla, px};
use vouy_design_core::doc::Color;
use vouy_design_core::prefs::ThemeChoice;

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub canvas: Hsla,
    /// The frame around the canvas: header and side panels.
    pub panel: Hsla,
    /// The hairline around floating surfaces.
    pub ring: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    /// Under the layers that are selected, and lighter under what they hold.
    pub picked: Hsla,
    pub picked_soft: Hsla,
    pub field: Hsla,
    pub line_strong: Hsla,
    pub text: Hsla,
    pub soft: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub selection: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub danger: Hsla,
    /// The surface of everything that floats over the canvas.
    pub menu: Hsla,
    /// Where a message to the agents is typed.
    pub composer: Hsla,
    /// Under what the person wrote in a chat.
    pub bubble: Hsla,
    /// The names of components.
    pub component: Hsla,
}

impl Global for Theme {}

/// Marks on the canvas sit on artwork of any colour, so they do not follow the theme.
pub const MARK: Hsla = Hsla { h: 0.578, s: 0.95, l: 0.55, a: 1. };
pub const GUIDE: Hsla = Hsla { h: 0.945, s: 0.9, l: 0.56, a: 1. };
pub const COMPONENT: Hsla = Hsla { h: 0.74, s: 0.75, l: 0.62, a: 1. };

struct Preset {
    dark: bool,
    bg: u32,
    text: u32,
    accent: u32,
}

const GRAPHITE: Preset = Preset { dark: true, bg: 0x0a0a0a, text: 0xf2f2f2, accent: 0xf2f2f2 };
const PAPER: Preset = Preset { dark: false, bg: 0xffffff, text: 0x111111, accent: 0x111111 };

fn channel(c: u32, shift: u32) -> f32 {
    ((c >> shift) & 0xff) as f32
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let m = |s| ((channel(a, s) * (1. - t) + channel(b, s) * t).round() as u32).min(255) << s;
    m(16) | m(8) | m(0)
}

fn hex(c: u32) -> Hsla {
    Rgba { r: channel(c, 16) / 255., g: channel(c, 8) / 255., b: channel(c, 0) / 255., a: 1. }.into()
}

fn build(p: &Preset) -> Theme {
    let Preset { dark, bg, text, accent } = *p;
    let ink = if dark { 0xffffff } else { 0x000000 };
    let veil = |a: f32| hsla(0., 0., if dark { 1. } else { 0. }, a);
    let pick = |on_dark: f32, on_light: f32| if dark { on_dark } else { on_light };
    Theme {
        dark,
        canvas: hex(bg),
        panel: hex(mix(bg, ink, pick(0.03, 0.))),
        ring: veil(pick(0.08, 0.08)),
        hover: veil(pick(0.065, 0.055)),
        selected: veil(pick(0.115, 0.095)),
        picked: MARK.opacity(pick(0.26, 0.17)),
        picked_soft: MARK.opacity(pick(0.10, 0.07)),
        field: veil(pick(0.055, 0.045)),
        line_strong: veil(pick(0.14, 0.13)),
        text: hex(text),
        soft: hex(mix(text, bg, pick(0.10, 0.14))),
        muted: hex(mix(text, bg, pick(0.24, 0.29))),
        faint: hex(mix(text, bg, pick(0.31, 0.33))),
        selection: MARK.opacity(pick(0.5, 0.28)),
        accent: hex(accent),
        on_accent: hex(if dark { 0x0a0a0a } else { 0xffffff }),
        danger: hex(if dark { 0xf87171 } else { 0xdc2626 }),
        menu: hex(mix(bg, ink, pick(0.095, 0.))),
        composer: hex(mix(bg, ink, pick(0.07, 0.045))),
        bubble: hex(mix(bg, ink, pick(0.085, 0.05))),
        component: Hsla { l: pick(0.8, 0.47), ..COMPONENT },
    }
}

impl Theme {
    pub fn get(cx: &App) -> Self {
        *cx.global::<Theme>()
    }

    /// The background of a new page, so that a new document sits well in the window it was made in.
    pub fn backdrop(cx: &App) -> Color {
        if Self::get(cx).dark { Color::rgb(0x18, 0x18, 0x18) } else { Color::rgb(0xF2, 0xF2, 0xF2) }
    }

    /// The soft shadow under a floating surface.
    pub fn shadow(&self) -> Vec<BoxShadow> {
        let ink = |a: f32| hsla(0., 0., 0., if self.dark { a * 3.5 } else { a });
        vec![BoxShadow::new(px(0.), px(1.), ink(0.05)).blur_radius(px(2.)), BoxShadow::new(px(0.), px(4.), ink(0.055)).blur_radius(px(14.))]
    }

    pub fn apply(choice: ThemeChoice, cx: &mut App) {
        let dark = match choice {
            ThemeChoice::System => !matches!(cx.window_appearance(), WindowAppearance::Light | WindowAppearance::VibrantLight),
            ThemeChoice::Light => false,
            ThemeChoice::Dark => true,
        };
        cx.set_global(build(if dark { &GRAPHITE } else { &PAPER }));
        cx.refresh_windows();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_colours_of_vouy() {
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
        let dark = build(&GRAPHITE);
        assert_eq!(dark.canvas, hex(0x0a0a0a));
        assert_eq!(dark.menu, hex(mix(0x0a0a0a, 0xffffff, 0.095)));
        assert_eq!(build(&PAPER).on_accent, hex(0xffffff));
    }

    #[test]
    fn small_text_can_be_read_in_both_themes() {
        let light = |c: Rgba| {
            let one = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * one(c.r) + 0.7152 * one(c.g) + 0.0722 * one(c.b)
        };
        for t in [build(&GRAPHITE), build(&PAPER)] {
            for surface in [t.panel, t.menu, t.composer] {
                for veil in [t.hover, t.field, t.selected, t.picked, t.picked_soft] {
                    let under = light(Rgba::from(surface).blend(veil.into()));
                    for (name, ink) in [("faint", t.faint), ("muted", t.muted), ("component", t.component)] {
                        let ink = light(ink.into());
                        let ratio = (ink.max(under) + 0.05) / (ink.min(under) + 0.05);
                        assert!(ratio >= 4.5, "{name} has {ratio}, dark {}", t.dark);
                    }
                }
            }
        }
    }
}
