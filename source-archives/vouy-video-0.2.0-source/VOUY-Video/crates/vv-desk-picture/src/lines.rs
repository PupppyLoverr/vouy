//! Lines over the picture: the outlines of other shapes, the safe area, the grid, and the lines a drag holds on to.

use gpui::{App, Bounds, Hsla, IntoElement, Pixels, Window, canvas, fill, point, prelude::*, px, size};

use crate::commands::command;
use crate::registry::Registry;
use crate::stage::Stage;
use crate::state::{Page, app};
use crate::theme::{BW, Theme};
use crate::ui::{Item, command_item};
use crate::{draw, prefs};

/// A shape that a film is often cut to: its name, its width for a height of 1, and the command that shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub name: &'static str,
    pub shape: f32,
    pub command: &'static str,
}

pub const OUTLINES: [Outline; 3] = [
    Outline { name: "9:16", shape: 9. / 16., command: "picture.tall" },
    Outline { name: "4:5", shape: 4. / 5., command: "picture.portrait" },
    Outline { name: "1:1", shape: 1., command: "picture.square" },
];

const SHOWN: &str = "picture_outlines";

fn is_on(o: &Outline, cx: &App) -> bool {
    prefs::get(cx).note::<Vec<String>>(SHOWN).is_some_and(|l| l.iter().any(|n| n == o.name))
}

fn turn(o: Outline, cx: &mut App) {
    prefs::set(cx, |p| {
        let mut list: Vec<String> = p.note(SHOWN).unwrap_or_default();
        let was = list.len();
        list.retain(|n| n != o.name);
        if list.len() == was {
            list.push(o.name.into());
        }
        p.more.insert(SHOWN.into(), list.into());
    });
    cx.refresh_windows();
}

/// The switch "Path" of the tool Movement.
const NO_PATH: &str = "picture_without_path";

pub fn shows_path(cx: &App) -> bool {
    !prefs::get(cx).note::<bool>(NO_PATH).unwrap_or(false)
}

pub fn register(r: &mut Registry) {
    let editor = |cx: &App| app(cx).read(cx).page == Page::Editor;
    for c in [
        command("picture.tall", "Outline of 9:16", "View", "crop-portrait", |_, cx| turn(OUTLINES[0], cx)).checked(|cx| is_on(&OUTLINES[0], cx)),
        command("picture.portrait", "Outline of 4:5", "View", "crop-portrait", |_, cx| turn(OUTLINES[1], cx)).checked(|cx| is_on(&OUTLINES[1], cx)),
        command("picture.square", "Outline of 1:1", "View", "crop-square", |_, cx| turn(OUTLINES[2], cx)).checked(|cx| is_on(&OUTLINES[2], cx)),
        command("picture.path", "Path", "Movement", "vector-spline", |_, cx| {
            prefs::set(cx, |p| {
                let hidden = p.note::<bool>(NO_PATH).unwrap_or(false);
                p.more.insert(NO_PATH.into(), (!hidden).into());
            });
            cx.refresh_windows();
        })
        .checked(shows_path),
    ] {
        r.command(c.needs(editor, "Open a film first"));
    }
}

/// The one menu of what can lie over the picture. An outline of the shape that the film has already is off.
pub fn menu(cx: &App) -> Vec<Item> {
    let film = app(cx).read(cx).shape();
    let mut items: Vec<Item> = OUTLINES
        .iter()
        .map(|o| match command_item(o.command, cx) {
            Item::Action(e) if same(o.shape, film) => Item::Action(e.checked(false).off(Some("The film has this shape".into()))),
            i => i,
        })
        .collect();
    items.push(Item::Line);
    items.extend(["view.safe_areas", "view.grid"].map(|c| command_item(c, cx)));
    items
}

/// True when any of them is over the picture.
pub fn any(cx: &App) -> bool {
    let p = prefs::get(cx);
    p.safe_areas || p.grid || OUTLINES.iter().any(|o| is_on(o, cx))
}

fn same(a: f32, b: f32) -> bool {
    (a / b.max(0.01) - 1.).abs() < 0.01
}

/// The largest part of a picture that has this shape, in its middle: left, top, width, height.
pub fn inside(shape: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
    let (iw, ih) = if w / h > shape { (h * shape, h) } else { (w, w / shape) };
    ((w - iw) / 2., (h - ih) / 2., iw, ih)
}

/// Draws all of them. `held` are the lines that a drag holds on to, in sequence pixels from the middle.
pub fn over(stage: Stage, held: [Option<f64>; 2], cx: &App) -> impl IntoElement + use<> {
    let t = *Theme::get(cx);
    let p = prefs::get(cx);
    let (safe, grid) = (p.safe_areas, p.grid);
    let shapes: Vec<Outline> = OUTLINES.into_iter().filter(|o| is_on(o, cx) && !same(o.shape, stage.width / stage.height)).collect();
    canvas(
        |_, _, _| {},
        move |area, _, window, cx| {
            let (x, y, w, h) = stage.rect();
            let o = area.origin + point(px(x), px(y));
            let frame = |window: &mut Window, (x, y, w, h): (f32, f32, f32, f32), color: Hsla| {
                let b = Bounds::new(o + point(px(x), px(y)), size(px(w), px(h)));
                window.paint_quad(gpui::outline(b.dilate(BW), t.scrim.opacity(0.4), gpui::BorderStyle::Solid));
                window.paint_quad(gpui::outline(b, color, gpui::BorderStyle::Solid));
            };
            let line = |window: &mut Window, x: f32, y: f32, w: f32, h: f32, color: Hsla| {
                let b = Bounds::new(o + point(px(x), px(y)), size(px(w), px(h)));
                window.paint_quad(fill(b, color));
            };
            let (soft, clear) = (t.on_scrim.opacity(0.4), t.on_scrim.opacity(0.75));
            if grid {
                for i in [1., 2.] {
                    line(window, (w * i / 3.).round(), 0., 1., h, soft);
                    line(window, 0., (h * i / 3.).round(), w, 1., soft);
                }
            }
            if safe {
                // The outer one for pictures, the inner one for words.
                for (part, color) in [(0.93, soft), (0.9, clear)] {
                    frame(window, (w * (1. - part) / 2., h * (1. - part) / 2., w * part, h * part), color);
                }
                line(window, w / 2. - 8., h / 2. - 0.5, 16., 1., soft);
                line(window, w / 2. - 0.5, h / 2. - 8., 1., 16., soft);
            }
            for s in &shapes {
                let r = inside(s.shape, w, h);
                frame(window, r, clear);
                named(s.name, o + point(px(r.0), px(r.1)), &t, window, cx);
            }
            // White on a dark edge, so that they are seen on every picture.
            let mut hold = |x: f32, y: f32, w: f32, h: f32| {
                let b: Bounds<Pixels> = Bounds::new(o + point(px(x), px(y)), size(px(w), px(h)));
                window.paint_quad(fill(b.dilate(BW), t.scrim.opacity(0.4)));
                window.paint_quad(fill(b, t.on_scrim));
            };
            if let Some(at) = held[0] {
                hold(w / 2. + at as f32 * stage.scale - 0.5, 0., 1., h);
            }
            if let Some(at) = held[1] {
                hold(0., h / 2. + at as f32 * stage.scale - 0.5, w, 1.);
            }
        },
    )
    .absolute()
    .size_full()
}

/// The name of an outline in its upper left corner.
fn named(name: &'static str, corner: gpui::Point<Pixels>, t: &Theme, window: &mut Window, cx: &mut App) {
    let at = corner + point(px(6.), px(6.));
    let b = Bounds::new(at, size(px(34.), px(18.)));
    window.paint_quad(fill(b, t.scrim).corner_radii(crate::theme::R_CLIP));
    draw::text(name, at + point(px(5.), px(1.)), 16., 12., true, t.on_scrim, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_is_as_large_as_the_picture_lets_it() {
        // A wide film: as high as the picture, in the middle.
        assert_eq!(inside(9. / 16., 1600., 900.), (546.875, 0., 506.25, 900.));
        assert_eq!(inside(1., 1600., 900.), (350., 0., 900., 900.));
        // A tall film: as wide as the picture.
        assert_eq!(inside(4. / 5., 900., 1600.), (0., 237.5, 900., 1125.));
        assert!(same(9. / 16., 1080. / 1920.) && !same(4. / 5., 1.));
    }
}
