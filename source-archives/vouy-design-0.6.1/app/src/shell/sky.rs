//! The sky of the start screen, as in vo.uy: a colour horizon with letters that shimmer. It stands still in a window that is not in front.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, RenderImage, Rgba, SharedString, Subscription, Task, Window, canvas, div, img, linear_color_stop, linear_gradient, prelude::*, px};

use crate::theme::Theme;
use crate::thumbs;

pub const HIGH: f32 = 470.;
const LINE: f32 = 18.;
const LETTER: f32 = 8.4;
/// How far the letters go over the edges.
const OVER: (f32, f32) = (64., 32.);
/// The letters change this often, and come back to the start after `STEPS`.
const TICK: Duration = Duration::from_millis(333);
const STEPS: usize = 27;

fn smooth(v: f32) -> f32 {
    let v = v.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

/// The tone and the strength of the sky at a place. `x` goes from -1 to 1 and `y` from 0 to 1.
fn sky(x: f32, y: f32) -> (f32, f32) {
    let radius = (0.50 * x).hypot(1.20 - y);
    let arc = 1.20 - radius;
    let crown = smooth((0.42 - arc) / 0.52);
    let spread = smooth((x.abs() - 0.12) / 0.83);
    let tone = 0.24 + 0.38 * crown + 0.44 * spread * smooth((0.54 - y) / 0.42);
    let edge = 1. - 0.32 * smooth((x.abs() - 0.65) / 0.35) * smooth(y / 0.48);
    (tone, edge * smooth((0.81 - arc) / 0.60) * smooth((1. - y) / 0.19))
}

fn wave(x: f32, y: f32, phase: f32) -> f32 {
    let angle = x * 4.5 - phase;
    (0.083 * angle.sin() + 0.022 * (2. * angle + y * 4.).sin()) * smooth((0.87 - y) / 0.32)
}

fn horizon(dark: bool) -> image::RgbaImage {
    const TONES: [[f32; 3]; 4] = [[30., 63., 216.], [246., 248., 255.], [165., 216., 255.], [56., 189., 248.]];
    image::RgbaImage::from_fn(560, 280, |i, j| {
        let (x, y) = (i as f32 / 279.5 - 1., j as f32 / 279.);
        let (value, strength) = sky(x, y + wave(x, y, 0.));
        let strength = strength * if (i + j) % 2 == 0 { 1. } else { 0.82 };
        let tone = smooth((value - 0.30) / 0.70) * 3.;
        let k = (tone as usize).min(2);
        let grain = ((i * 137 + j * 379 + i * j * 53) % 97) as f32 / 97. - 0.5;
        let part = |c: usize| (TONES[k][c] + (TONES[k + 1][c] - TONES[k][c]) * (tone - k as f32) + grain * 9.) as u8;
        image::Rgba([part(0), part(1), part(2), (strength * if dark { 219. } else { 126. }) as u8])
    })
}

/// The rows of letters over a sky this wide, each with its strength.
fn letters(wide: f32, step: usize) -> Vec<(SharedString, f32)> {
    const SIGNS: &[u8] = b" =+xX0S8#@";
    let columns = ((wide + 2. * OVER.0) / LETTER).ceil().clamp(1., 480.) as usize;
    let high = HIGH + 2. * OVER.1;
    let rows = (high / LINE).ceil() as usize;
    let phase = (step % STEPS) as f32 * std::f32::consts::TAU / STEPS as f32;
    let row = |row: usize| {
        let v = (row as f32 + 0.5) / rows as f32;
        let sign = |column: usize| {
            let x = (column as f32 + 0.5) / columns as f32 * 2. - 1.;
            let (value, strength) = sky(x, v + wave(x, v, phase));
            let chance = |seed: u32| {
                let z = ((row * 997 + column * 3719) as u32).wrapping_add(seed.wrapping_mul(773)).wrapping_mul(2654435761);
                let z = (z ^ (z >> 16)).wrapping_mul(0x7feb352d);
                ((z ^ (z >> 16)) % 1000) as f32 / 1000.
            };
            let room = smooth((0.53 + 0.10 * x.powi(2) - v) / 0.23);
            if v * high - OVER.1 < 20. || chance(0) > 0.78 * strength.sqrt() * room {
                return ' ';
            }
            let at = (value * 10. + chance(2) * 2.4 + chance(3) * 0.65 - 1.).round() as usize;
            SIGNS[at.min(SIGNS.len() - 1)] as char
        };
        let strength = sky(0., v).1 * (0.25 + 0.75 * smooth((v - 0.065) / 0.11));
        ((0..columns).map(sign).collect::<String>().into(), strength)
    };
    // Nothing stands in the lower part.
    (0..(rows * 64).div_ceil(100)).map(row).collect()
}

pub struct Sky {
    /// The picture, for dark or light.
    image: Option<(bool, Arc<RenderImage>)>,
    /// The corner at the top left, which follows the frame around it.
    pub round: f32,
    wide: f32,
    step: usize,
    /// Moves the letters while the window is in front.
    beat: Option<Task<()>>,
    _front: Subscription,
}

impl Sky {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let front = cx.observe_window_activation(window, |this, window, cx| this.set_front(window.is_window_active(), cx));
        let mut this = Self { image: None, round: 0., wide: 0., step: 0, beat: None, _front: front };
        this.set_front(window.is_window_active(), cx);
        this
    }

    fn set_front(&mut self, front: bool, cx: &mut Context<Self>) {
        // The clock of tests stands still.
        self.beat = (front && !cx.reduce_motion() && !cfg!(test)).then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    let next = this.update(cx, |this, cx| {
                        this.step = (this.step + 1) % STEPS;
                        cx.notify();
                    });
                    if next.is_err() {
                        return;
                    }
                }
            })
        });
    }
}

impl Render for Sky {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::get(cx);
        if self.image.as_ref().is_none_or(|(dark, _)| *dark != t.dark) {
            let old = std::mem::replace(&mut self.image, thumbs::upload(horizon(t.dark)).map(|image| (t.dark, image)));
            if let Some((_, old)) = old {
                cx.drop_image(old, None);
            }
        }
        let round = px(self.round);
        let image =
            self.image.as_ref().map(|(_, image)| img(image.clone()).absolute().inset_0().size_full().rounded_tl(round).object_fit(gpui::ObjectFit::Fill));
        let strength = if t.dark { 0.39 } else { 0.24 };
        let lines = letters(self.wide, self.step)
            .into_iter()
            .enumerate()
            .map(|(i, (line, s))| div().absolute().left_0().top(px(i as f32 * LINE)).opacity(s * strength).child(line));
        let ink: Rgba = gpui::rgb(if t.dark { 0xd6f4ff } else { 0x14389c });
        let (solid, clear) = (t.canvas, t.canvas.opacity(0.));
        let fade = |angle: f32, strength: f32| linear_gradient(angle, linear_color_stop(solid.opacity(strength), 0.), linear_color_stop(clear, 1.));
        let this = cx.entity().downgrade();
        let measure = canvas(
            move |bounds, _, cx| {
                let this = this.clone();
                let wide = f32::from(bounds.size.width);
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.wide != wide {
                            this.wide = wide;
                            cx.notify();
                        }
                    });
                });
            },
            |_, _, _, _| {},
        );
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .children(image)
            .child(
                div()
                    .absolute()
                    .left(px(-OVER.0))
                    .right(px(-OVER.0))
                    .top(px(-OVER.1))
                    .bottom(px(-OVER.1))
                    .font_family("Geist Mono")
                    .text_size(px(14.))
                    .line_height(px(LINE))
                    .whitespace_nowrap()
                    .text_color(ink)
                    .children(lines),
            )
            .child(measure.absolute().inset_0())
            .child(div().absolute().top_0().left_0().right_0().h(px(92.)).rounded_tl(round).bg(fade(180., if t.dark { 0.48 } else { 0.24 })))
            .child(div().absolute().bottom_0().left_0().right_0().h(gpui::relative(0.29)).bg(fade(0., 1.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_ends_softly_and_its_letters_repeat() {
        for x in [-1., -0.4, 0., 0.4, 1.] {
            assert_eq!(sky(x, 1.).1, 0.);
            assert!((wave(x, 0.3, 0.) - wave(x, 0.3, std::f32::consts::TAU)).abs() < 1e-4);
        }
        assert_eq!(letters(900., 0), letters(900., STEPS));
        let rows = letters(900., 0);
        assert!(rows.iter().any(|(line, _)| !line.trim().is_empty()) && rows.last().unwrap().0.len() == rows[0].0.len());
    }
}
