//! Title designs. Each one lays text and shapes out on a `Stage`, so it works at any frame shape and length.

mod again;
mod chart;

pub use again::{Redrawn, made, redraw, remember};

use crate::kit::{expr, keys, map, words};
use crate::stage::*;
use crate::{Asset, Kind, Layer};
use vv_core::{Ease, Param, Project};

/// Key, label and default. Keys that start with "color" hold a colour.
type Field = (&'static str, &'static str, &'static str);

struct Title {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tags: &'static str,
    seconds: f64,
    fields: &'static [Field],
    draw: fn(&mut Stage),
}

const fn t(
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tags: &'static str,
    seconds: f64,
    fields: &'static [Field],
    draw: fn(&mut Stage),
) -> Title {
    Title { id, name, category, tags, seconds, fields, draw }
}

const NAME: Field = ("name", "Name", "Maya Okafor");
const ROLE: Field = ("role", "Role", "Marine biologist");
const ACCENT: Field = ("color", "Colour", "#ffb238");

static TITLES: &[Title] = &[
    t("lower-third-clean", "Clean lower third", "Lower thirds", "name role interview speaker person simple", 5.0, &[NAME, ROLE, ACCENT], |s| {
        let (x, y, u) = (s.left(), s.low(), s.u);
        let name = text(s.text("name"), SANS, 58.0).weight(700.0).left().within(s.safe_w() - 40.0 * u, 2).lead(1.08);
        let role = text(s.text("role"), SANS, 34.0).weight(400.0).left().within(s.safe_w() - 40.0 * u, 2);
        let (a, b) = (name.fit(u), role.fit(u));
        let h = a.h + 30.0 * u + b.h;
        let c = s.color("color");
        s.block("Bar", [x + 4.0 * u, y], [8.0 * u, h + 26.0 * u], 4.0 * u, &c, Grow::Bottom, 0.0, 0.6);
        s.write(&name.at(x + 34.0 * u, y - h / 2.0 + a.h / 2.0).enter("mask_up", "line", 0.8, 0.12).leave("fade", 0.35));
        s.write(&role.at(x + 34.0 * u, y + h / 2.0 - b.h / 2.0).enter("mask_up", "line", 0.8, 0.26).leave("fade", 0.35));
    }),
    t("lower-third-card", "Card lower third", "Lower thirds", "name role interview box white", 5.0, &[NAME, ROLE, ("color", "Colour", "#2f6bff")], |s| {
        let (x, u) = (s.left(), s.u);
        let name = text(s.text("name"), SANS, 50.0).weight(700.0).color("#101113").left().plain().within(s.safe_w() - 120.0 * u, 1);
        let role = text(s.text("role"), SANS, 30.0).weight(500.0).left().plain().within(s.safe_w() - 120.0 * u, 1);
        let (a, b, c) = (name.fit(u), role.fit(u), s.color("color"));
        let (w1, h1, w2, h2) = (a.w + 64.0 * u, a.h + 50.0 * u, b.w + 48.0 * u, b.h + 36.0 * u);
        let y = s.low() - h2 / 2.0;
        s.block("Card", [x + w1 / 2.0, y], [w1, h1], 0.0, "#ffffff", Grow::Left, 0.0, 0.7);
        s.block("Role card", [x + w2 / 2.0, y + h1 / 2.0 + h2 / 2.0], [w2, h2], 0.0, &c, Grow::Left, 0.18, 0.7);
        s.write(&name.at(x + 32.0 * u, y).enter("rise", "char", 0.7, 0.28).overlap(88.0).leave("fade", 0.3));
        s.write(&role.color(ink_on(&c)).at(x + 24.0 * u, y + h1 / 2.0 + h2 / 2.0).enter("fade", "all", 0.5, 0.5).leave("fade", 0.3));
    }),
    t("lower-third-line", "Line lower third", "Lower thirds", "name role interview thin elegant", 5.0, &[NAME, ROLE, ("color", "Colour", "#ffffff")], |s| {
        let (x, y, u) = (s.left(), s.low(), s.u);
        let name = text(s.text("name"), SPACE, 52.0).weight(600.0).left().within(s.safe_w(), 2);
        let role = text(s.text("role"), SPACE, 28.0).weight(400.0).left().upper().spaced(120.0).within(s.safe_w(), 2);
        let (a, b, c) = (name.fit(u), role.fit(u), s.color("color"));
        let w = (a.w.max(b.w) + 20.0 * u).min(s.safe_w());
        s.block("Line", [x + w / 2.0, y], [w, 3.0 * u], 0.0, &c, Grow::Left, 0.0, 0.9);
        s.write(&name.at(x, y - 26.0 * u - a.h / 2.0).enter("mask_up", "all", 0.8, 0.25).leave("mask_down", 0.4));
        s.write(&role.at(x, y + 26.0 * u + b.h / 2.0).enter("mask_down", "all", 0.8, 0.35).leave("mask_up", 0.4));
    }),
    t(
        "lower-third-serif",
        "Serif lower third",
        "Lower thirds",
        "name role elegant wedding fashion art",
        5.0,
        &[NAME, ROLE, ("color", "Colour", "#f1e3c8")],
        |s| {
            let (x, y, u, c) = (s.left(), s.low(), s.u, s.color("color"));
            let name = text(s.text("name"), SERIF, 78.0).weight(400.0).italic().left().within(s.safe_w(), 2).lead(1.0);
            let role = text(s.text("role"), SANS, 24.0).weight(500.0).left().upper().spaced(220.0).color(&c).within(s.safe_w(), 2);
            let (a, b) = (name.fit(u), role.fit(u));
            s.write(&name.at(x, y - a.h / 2.0).enter("blur", "word", 1.1, 0.0).leave("blur", 0.5));
            s.write(&role.at(x, y + 34.0 * u + b.h / 2.0).enter("tracking", "all", 1.3, 0.35).leave("fade", 0.4));
        },
    ),
    t(
        "lower-third-bold",
        "Bold lower third",
        "Lower thirds",
        "name role sport strong condensed block",
        5.0,
        &[NAME, ROLE, ("color", "Colour", "#ffe11a")],
        |s| {
            let (x, u, c) = (s.left(), s.u, s.color("color"));
            let name = text(s.text("name"), ANTON, 78.0).weight(400.0).left().upper().plain().color(ink_on(&c)).within(s.safe_w() - 60.0 * u, 1);
            let role = text(s.text("role"), SANS, 30.0).weight(700.0).left().upper().spaced(40.0).within(s.safe_w() - 40.0 * u, 1).plain();
            let (a, b) = (name.fit(u), role.fit(u));
            let (h1, h2) = (a.h + 52.0 * u, b.h + 38.0 * u);
            let y = s.low() - h2 / 2.0;
            s.block("Role block", [x + (b.w + 40.0 * u) / 2.0, y + (h1 + h2) / 2.0], [b.w + 40.0 * u, h2], 0.0, "#101113", Grow::Top, 0.3, 0.5);
            s.block("Name block", [x + (a.w + 52.0 * u) / 2.0, y], [a.w + 52.0 * u, h1], 0.0, &c, Grow::Left, 0.0, 0.5);
            s.write(&name.at(x + 26.0 * u, y).enter("mask_up", "all", 0.5, 0.2).leave("mask_down", 0.25));
            s.write(&role.at(x + 20.0 * u, y + (h1 + h2) / 2.0).enter("fade", "all", 0.35, 0.55).leave("fade", 0.2));
        },
    ),
    t(
        "lower-third-glass",
        "Dark glass lower third",
        "Lower thirds",
        "name role rounded modern technology",
        5.0,
        &[NAME, ROLE, ("color", "Colour", "#5ee0c0")],
        |s| {
            let (x, y, u, c) = (s.left(), s.low(), s.u, s.color("color"));
            let name = text(s.text("name"), SANS, 44.0).weight(600.0).left().plain().within(s.safe_w() - 150.0 * u, 1);
            let role = text(s.text("role"), SANS, 27.0).weight(400.0).left().plain().color("#ffffffb8").within(s.safe_w() - 150.0 * u, 1);
            let (a, b) = (name.fit(u), role.fit(u));
            let (w, h) = (a.w.max(b.w) + 116.0 * u, a.h + b.h + 78.0 * u);
            let p = map! { color: "#0d0f14cc", size: [w, h], radius: 22.0 * u, stroke: 1.5 * u, stroke_color: "#ffffff2e" };
            let at = [x + w / 2.0, y];
            s.shape("Card", "rectangle", p, at, [w, h], Grow::Pop, 0.0, 0.5, 0.0);
            s.shape(
                "Dot",
                "ellipse",
                map! { color: c.as_str(), size: [18.0 * u, 18.0 * u] },
                [x + 40.0 * u, y],
                [18.0 * u, 18.0 * u],
                Grow::Pop,
                0.3,
                0.4,
                0.1,
            );
            s.write(&name.at(x + 72.0 * u, y - h / 2.0 + 28.0 * u + a.h / 2.0).enter("rise", "word", 0.6, 0.25).leave("fade", 0.25));
            s.write(&role.at(x + 72.0 * u, y + h / 2.0 - 28.0 * u - b.h / 2.0).enter("rise", "word", 0.6, 0.35).leave("fade", 0.25));
        },
    ),
    t("lower-third-minimal", "Minimal lower third", "Lower thirds", "name role one line small quiet", 4.0, &[NAME, ROLE], |s| {
        let (x, y, u) = (s.left(), s.low(), s.u);
        let name = text(s.text("name"), SANS, 36.0).weight(600.0).left().within(s.safe_w(), 1);
        let a = name.fit(u);
        let role = text(s.text("role"), SANS, 36.0).weight(300.0).left().color("#ffffffc4");
        let beside = s.safe_w() - a.w - 26.0 * u;
        let b = role.clone().within(beside.max(1.0), 1).fit(u);
        // Side by side while the role keeps a readable size, below the name otherwise.
        let role = if b.size > 30.0 * u { role.within(beside, 1).at(x + a.w + 22.0 * u, y) } else { role.within(s.safe_w(), 1).at(x, y + 52.0 * u) };
        s.write(&name.at(x, y).enter("blur", "all", 0.7, 0.0).leave("blur", 0.4));
        s.write(&role.enter("blur", "all", 0.7, 0.18).leave("blur", 0.4));
    }),
    t("lower-third-tag", "Tag lower third", "Lower thirds", "name role pill label podcast", 5.0, &[NAME, ROLE, ("color", "Colour", "#ff5a3c")], |s| {
        let (x, y, u, c) = (s.left(), s.low(), s.u, s.color("color"));
        let name = text(s.text("name"), SYNE, 58.0).weight(700.0).left().within(s.safe_w(), 1);
        let role = text(s.text("role"), SANS, 26.0).weight(600.0).left().plain().color(ink_on(&c)).within(s.safe_w() - 44.0 * u, 1);
        let (a, b) = (name.fit(u), role.fit(u));
        let (w, h) = (b.w + 44.0 * u, b.h + 32.0 * u);
        s.block("Tag", [x + w / 2.0, y - a.h / 2.0 - h / 2.0 - 22.0 * u], [w, h], h / 2.0, &c, Grow::Pop, 0.0, 0.45);
        s.write(&role.at(x + 22.0 * u, y - a.h / 2.0 - h / 2.0 - 22.0 * u).enter("fade", "all", 0.3, 0.18).leave("fade", 0.2));
        s.write(&name.at(x, y).enter("mask_up", "word", 0.7, 0.15).leave("mask_down", 0.35));
    }),
    t(
        "title-centred",
        "Centred title",
        "Titles",
        "simple plain heading subtitle",
        4.0,
        &[("title", "Title", "The long way home"), ("subtitle", "Subtitle", "A story in three parts")],
        |s| {
            pair(
                s,
                text(s.text("title"), SANS, 118.0).weight(700.0).spaced(-20.0).lead(1.04).enter("rise", "word", 0.9, 0.0).leave("fade", 0.5),
                text(s.text("subtitle"), SANS, 42.0).weight(400.0).color("#ffffffd0").enter("fade", "all", 0.8, 0.45).leave("fade", 0.4),
                44.0,
            );
        },
    ),
    t(
        "title-bold",
        "Bold title",
        "Titles",
        "strong heavy big headline impact",
        4.0,
        &[("title", "Title", "No way back"), ("subtitle", "Subtitle", "Episode four"), ("color", "Colour", "#ff4b2b")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let title = text(s.text("title"), ANTON, 230.0).weight(400.0).upper().lead(1.06).within(s.safe_w(), 3);
            let sub = text(s.text("subtitle"), SANS, 36.0).weight(700.0).upper().spaced(160.0).plain().color(ink_on(&c)).within(s.safe_w() - 60.0 * u, 1);
            let (a, b) = (title.fit(u), sub.fit(u));
            s.write(&title.at(0.0, -36.0 * u).enter("mask_up", "word", 0.8, 0.0).leave("mask_down", 0.4).overlap(60.0));
            if b.h > 0.0 && !s.text("subtitle").trim().is_empty() {
                let (y, size) = (-36.0 * u + a.h / 2.0 + 74.0 * u, [b.w + 60.0 * u, b.h + 40.0 * u]);
                s.block("Block", [0.0, y], size, 0.0, &c, Grow::Wide, 0.35, 0.5);
                s.write(&sub.at(0.0, y).enter("fade", "all", 0.3, 0.6).leave("fade", 0.2));
            }
        },
    ),
    t("title-minimal", "Minimal title", "Titles", "small quiet spaced modern", 4.0, &[("title", "Title", "Northern light")], |s| {
        let title = text(s.text("title"), SANS, 46.0).weight(500.0).upper().spaced(420.0).within(s.safe_w(), 2).lead(1.7);
        s.write(&title.enter("fade", "char", 1.4, 0.0).order("random").overlap(75.0).leave("fade", 0.7));
    }),
    t(
        "title-elegant",
        "Elegant serif title",
        "Titles",
        "wedding fashion luxury classic refined",
        5.0,
        &[("title", "Title", "Letters to the sea"), ("subtitle", "Subtitle", "Spring collection"), ("color", "Colour", "#e9d3a6")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let title = text(s.text("title"), SERIF, 168.0).weight(400.0).lead(0.98).within(s.safe_w(), 3);
            let sub = text(s.text("subtitle"), SANS, 28.0).weight(500.0).upper().spaced(380.0).color(&c).within(s.safe_w(), 2).lead(1.6);
            let (a, b) = (title.fit(u), sub.fit(u));
            let y = -30.0 * u;
            s.block("Line", [0.0, y + a.h / 2.0 + 58.0 * u], [120.0 * u, 2.0 * u], 0.0, &c, Grow::Wide, 0.6, 1.0);
            s.write(&title.at(0.0, y).enter("blur", "word", 1.4, 0.0).overlap(60.0).leave("blur", 0.7));
            s.write(&sub.at(0.0, y + a.h / 2.0 + 100.0 * u + b.h / 2.0).enter("tracking", "all", 1.4, 0.6).leave("fade", 0.5));
        },
    ),
    t(
        "title-gradient",
        "Gradient title",
        "Titles",
        "colourful modern technology app",
        4.0,
        &[("title", "Title", "Built for speed"), ("color", "Colour", "#8be9ff"), ("color2", "Second colour", "#c07bff")],
        |s| {
            let more = map! { fill: "gradient", color2: s.color("color2"), gradient_angle: 20.0 };
            let title = text(s.text("title"), SPACE, 176.0).weight(700.0).spaced(-25.0).lead(1.0).color(s.color("color")).within(s.safe_w(), 3).with(more);
            s.write(&title.enter("scale", "word", 0.9, 0.0).leave("fade", 0.4));
        },
    ),
    t(
        "title-outline",
        "Outline title",
        "Titles",
        "stroke hollow poster fashion sport",
        4.0,
        &[("title", "Title", "Run wild"), ("color", "Colour", "#ffffff")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let base = text(s.text("title"), ANTON, 230.0).weight(400.0).upper().plain().lead(1.0).color(&c).within(s.safe_w(), 2);
            let a = base.fit(u);
            let step = a.size * 0.94 * a.lines as f64 + 8.0 * u;
            for (i, dy) in [-1.0, 1.0].into_iter().enumerate() {
                let line = map! { stroke_only: true, stroke: 3.0 * u, stroke_color: alpha(&c, 0.75) };
                let anim = if dy < 0.0 { "mask_up" } else { "mask_down" };
                s.write(&base.clone().at(0.0, dy * step).with(line).enter(anim, "all", 0.8, 0.35 + 0.08 * i as f64).leave("fade", 0.3));
            }
            s.write(&base.enter("mask_up", "char", 0.8, 0.0).overlap(80.0).leave("mask_down", 0.4));
        },
    ),
    t(
        "title-retro",
        "Retro stack title",
        "Titles",
        "seventies colourful shadow stripes vintage",
        4.0,
        &[("title", "Title", "Sunset drive"), ("color", "Colour", "#f6e7c1"), ("color2", "Second colour", "#e4572e"), ("color3", "Third colour", "#17bebb")],
        |s| {
            let u = s.u;
            let base = text(s.text("title"), SYNE, 170.0).weight(800.0).plain().lead(1.0).within(s.safe_w(), 3);
            let k = base.fit(u).size * 0.045;
            for (i, c) in [s.color("color3"), s.color("color2"), s.color("color")].into_iter().enumerate() {
                let d = k * (2 - i) as f64;
                s.write(&base.clone().color(c).at(d - k, d - k).enter("drop", "word", 0.9, 0.12 * (2 - i) as f64).leave("drop", 0.4));
            }
        },
    ),
    t(
        "title-handwritten",
        "Handwritten title",
        "Titles",
        "script personal vlog travel note",
        4.0,
        &[("title", "Title", "Our little garden"), ("color", "Colour", "#ffd166")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let title = text(s.text("title"), HAND, 190.0).weight(700.0).lead(0.86).within(s.safe_w(), 3);
            let a = title.fit(u);
            s.write(&title.at(0.0, -20.0 * u).enter("fade", "char", 1.3, 0.0).overlap(75.0).leave("fade", 0.4));
            let (w, y) = (a.w * 0.44, a.h / 2.0 + 42.0 * u);
            let path = format!("M{:.0},0 C{:.0},-14 {:.0},-10 {:.0},2 S{:.0},10 {:.0},-6", -w, -w * 0.4, w * 0.2, w * 0.55, w * 0.9, w);
            let mut p = map! { color: "#00000000", path: path, stroke: 8.0 * u, stroke_color: c };
            p.insert("trim".into(), s.run(0.0, 1.0, 0.0, 0.7, SMOOTH));
            let (a, b) = (s.t(1.0), s.len);
            s.add("Underline", "path", p, fade_out(s, map! { position: [0.0, y] }, b - a, 0.4), a, b);
        },
    ),
    t(
        "opener-gradient",
        "Flowing colour opener",
        "Openers",
        "background mesh start intro modern",
        5.0,
        &[
            ("title", "Title", "Studio notes"),
            ("subtitle", "Subtitle", "Season two"),
            ("color", "Colour", "#5b2be0"),
            ("color2", "Second colour", "#ff5c8a"),
            ("color3", "Third colour", "#12b5cb"),
        ],
        |s| {
            let p =
                map! { color: s.color("color"), color2: s.color("color2"), color3: s.color("color3"), color4: "#0b0b14", speed: 0.5, scale: 1.0, grain: 5.0 };
            s.back("Background", "mesh", p, 0.35);
            pair(
                s,
                text(s.text("title"), SYNE, 160.0).weight(700.0).lead(1.0).spaced(-20.0).plain().enter("mask_up", "word", 1.0, 0.25).leave("mask_down", 0.5),
                text(s.text("subtitle"), SANS, 40.0).weight(500.0).plain().color("#ffffffd8").enter("fade", "all", 0.8, 0.8).leave("fade", 0.4),
                56.0,
            );
        },
    ),
    t(
        "opener-grid",
        "Technical grid opener",
        "Openers",
        "background technology blueprint start intro product",
        5.0,
        &[("title", "Title", "How it works"), ("subtitle", "Subtitle", "Part one: the engine"), ("color", "Colour", "#4cc2ff")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            s.back("Background", "gradient", map! { shape: "radial", color: "#12202e", color2: "#070b10", spread: 1.1 }, 0.3);
            s.back("Grid", "grid", map! { style: "lines", color: alpha(&c, 0.16), size: 90.0 * u, width: 1.5 * u, speed: 0.15 }, 0.6);
            let (w, h, arm) = (s.w * 0.43, if s.tall() { s.h * 0.2 } else { s.h * 0.34 }, 46.0 * u);
            let path = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y): (f64, f64)| format!("M{:.1},{:.1} L{:.1},{:.1} L{:.1},{:.1}", x * w, y * (h - arm), x * w, y * h, x * (w - arm), y * h))
                .join(" ");
            let mut p = map! { color: "#00000000", path: path, stroke: 4.0 * u, stroke_color: c.as_str() };
            p.insert("trim".into(), s.run(0.0, 1.0, 0.1, 0.9, SMOOTH));
            let len = s.len;
            let t = fade_out(s, map! {}, len, 0.4);
            s.add("Corners", "path", p, t, 0, len);
            pair(
                s,
                text(s.text("title"), SPACE, 140.0)
                    .weight(700.0)
                    .spaced(-20.0)
                    .lead(1.02)
                    .plain()
                    .within(w * 1.75, 3)
                    .enter("decode", "char", 1.1, 0.3)
                    .leave("fade", 0.4),
                text(s.text("subtitle"), MONO, 32.0)
                    .weight(400.0)
                    .color(&c)
                    .plain()
                    .within(w * 1.75, 2)
                    .enter("typewriter", "char", 1.0, 1.0)
                    .leave("fade", 0.3),
                50.0,
            );
        },
    ),
    t(
        "opener-split",
        "Split opener",
        "Openers",
        "two halves line slide start intro",
        4.5,
        &[
            ("title", "First line", "Two cities"),
            ("subtitle", "Second line", "One kitchen"),
            ("color", "Colour", "#f2efe9"),
            ("color2", "Background", "#1d3b34"),
        ],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            s.back("Background", "solid", map! { color: s.color("color2") }, 0.3);
            let a = text(s.text("title"), OSWALD, 150.0).weight(700.0).upper().plain().color(&c).lead(1.1).within(s.safe_w(), 2);
            let b = text(s.text("subtitle"), OSWALD, 150.0).weight(300.0).upper().plain().color(&c).lead(1.1).within(s.safe_w(), 2);
            let (fa, fb) = (a.fit(u), b.fit(u));
            let w = fa.w.max(fb.w);
            s.block("Line", [0.0, 0.0], [w, 5.0 * u], 0.0, &c, Grow::Wide, 0.15, 0.8);
            s.write(&a.at(0.0, -40.0 * u - fa.h / 2.0).enter("mask_up", "line", 0.9, 0.5).leave("mask_down", 0.4));
            s.write(&b.at(0.0, 40.0 * u + fb.h / 2.0).enter("mask_down", "line", 0.9, 0.5).leave("mask_up", 0.4));
        },
    ),
    t(
        "opener-particles",
        "Golden dust opener",
        "Openers",
        "awards gala luxury sparkle start intro",
        6.0,
        &[("title", "Title", "The evening gala"), ("subtitle", "Subtitle", "Annual awards"), ("color", "Colour", "#f5c86b")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            s.back("Background", "gradient", map! { shape: "radial", color: shade(&c, 0.24), color2: "#060504", spread: 0.9 }, 0.5);
            let p = map! {
                preset: "magic", color: c.as_str(), color2: alpha(&c, 0.0), rate: 70.0, life: 4.0, size: 7.0 * u, size_end: 1.0, speed: 60.0 * u,
                turbulence: 50.0 * u, blend: "add",
            };
            add_light(s.back("Dust", "particles", p, 0.8));
            let title = text(s.text("title"), PLAYFAIR, 140.0)
                .weight(700.0)
                .plain()
                .color("#fff6e0")
                .lead(1.05)
                .within(s.safe_w(), 3)
                .with(map! { fill: "gradient", color2: c.as_str(), gradient_angle: 90.0 });
            pair(
                s,
                title.enter("blur", "char", 1.6, 0.4).overlap(85.0).leave("fade", 0.6),
                text(s.text("subtitle"), SANS, 30.0).weight(500.0).upper().spaced(360.0).plain().color(&c).enter("fade", "all", 1.2, 1.3).leave("fade", 0.5),
                62.0,
            );
        },
    ),
    t(
        "opener-stomp",
        "Stomp opener",
        "Openers",
        "kinetic fast energy sport words hit",
        4.0,
        &[("text", "Words", "This is how we move"), ("color", "Colour", "#ff3d2e"), ("color2", "Second colour", "#f7f4ee")],
        |s| kinetic(s, ANTON, 400.0, "stomp"),
    ),
    t(
        "cinema-wide",
        "Widescreen title",
        "Cinematic",
        "film letterbox movie spaced epic",
        6.0,
        &[("title", "Title", "The last harbour"), ("subtitle", "Subtitle", "A film by Ines Moreau")],
        |s| {
            let bar = if s.tall() { s.h * 0.16 } else { ((s.h - s.w / 2.39) / 2.0).max(s.h * 0.06) };
            for (name, y, side) in [("Top bar", -s.h / 2.0 + bar / 2.0, Grow::Top), ("Bottom bar", s.h / 2.0 - bar / 2.0, Grow::Bottom)] {
                let (w, c) = (s.w + 4.0, "#000000");
                s.block(name, [0.0, y], [w, bar], 0.0, c, side, 0.0, 1.0);
            }
            pair(
                s,
                text(s.text("title"), PLAYFAIR, 116.0).weight(500.0).upper().spaced(200.0).lead(1.25).enter("tracking", "all", 2.6, 0.5).leave("fade", 0.9),
                text(s.text("subtitle"), SANS, 26.0).weight(400.0).upper().spaced(420.0).enter("fade", "all", 1.4, 1.5).leave("fade", 0.7),
                66.0,
            );
        },
    ),
    t(
        "cinema-credit",
        "Opening credit",
        "Cinematic",
        "film by director cast names",
        4.5,
        &[("role", "Role", "Directed by"), ("name", "Name", "Ines Moreau")],
        |s| {
            let u = s.u;
            let role = text(s.text("role"), SANS, 26.0).weight(400.0).spaced(80.0).color("#ffffffcc").within(s.safe_w(), 1);
            let name = text(s.text("name"), PLAYFAIR, 64.0).weight(500.0).spaced(60.0).within(s.safe_w(), 2);
            let a = name.fit(u);
            s.write(&role.at(0.0, -a.h / 2.0 - 40.0 * u).enter("fade", "all", 1.2, 0.0).leave("fade", 0.8));
            s.write(&name.enter("fade", "char", 1.6, 0.3).overlap(85.0).leave("fade", 0.8));
        },
    ),
    t(
        "trailer-line",
        "Trailer line",
        "Cinematic",
        "film teaser black text flash epic",
        3.0,
        &[("text", "Text", "Some doors should stay closed"), ("color", "Colour", "#e8eef5")],
        |s| {
            let u = s.u;
            s.back("Black", "solid", map! { color: "#000000" }, 0.0);
            let line = text(s.text("text"), OSWALD, 96.0).weight(500.0).upper().spaced(180.0).lead(1.3).plain().color(s.color("color")).within(s.safe_w(), 4);
            let glow = line.clone().with(map! { shadow_color: "#7fb4ffa0", shadow_blur: 60.0 * u });
            s.write(&glow.enter("zoom_blur", "all", 0.7, 0.1).leave("fade", 0.5));
            let len = s.len;
            if let Some(l) = s.out.last_mut() {
                l.clip.transform.insert("scale".into(), keys(&[(0, [100.0, 100.0], Ease::Linear), (len - 1, [106.0, 106.0], Ease::Linear)]));
            }
        },
    ),
    t(
        "cinema-glow",
        "Glowing film title",
        "Cinematic",
        "movie fantasy science fiction light big",
        6.0,
        &[("title", "Title", "Aurora"), ("subtitle", "Subtitle", "Coming this winter"), ("color", "Colour", "#6fd3ff")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            s.back("Black", "gradient", map! { shape: "radial", color: shade(&c, 0.16), color2: "#010204", spread: 0.8 }, 0.4);
            add_light(s.back(
                "Dust",
                "particles",
                map! { preset: "dust", color: alpha(&c, 0.7), rate: 60.0, size: 4.0 * u, size_end: 4.0 * u, speed: 24.0 * u },
                0.8,
            ));
            let title = text(s.text("title"), SERIF, 250.0).weight(400.0).upper().spaced(120.0).lead(1.0).plain().within(s.safe_w(), 2);
            let halo = title.clone().color(alpha(&c, 0.0)).with(map! { shadow_color: alpha(&c, 0.95), shadow_blur: 90.0 * u });
            s.write(&halo.enter("fade", "all", 2.2, 0.5).leave("fade", 0.8));
            pair(
                s,
                title.enter("blur", "char", 1.8, 0.4).order("center").overlap(80.0).leave("blur", 0.8),
                text(s.text("subtitle"), SANS, 28.0)
                    .weight(400.0)
                    .upper()
                    .spaced(480.0)
                    .plain()
                    .color("#ffffffc8")
                    .enter("fade", "all", 1.4, 1.6)
                    .leave("fade", 0.6),
                80.0,
            );
        },
    ),
    t(
        "place-and-date",
        "Place and date",
        "Documentary",
        "location typewriter report time caption",
        5.0,
        &[("place", "Place", "Tromsø, Norway"), ("date", "Date", "14 February, 06:20")],
        |s| {
            let (x, y, u) = (s.left(), s.low(), s.u);
            let a = text(s.text("place"), MONO, 44.0).weight(600.0).left().within(s.safe_w(), 2);
            let b = text(s.text("date"), MONO, 32.0).weight(400.0).left().color("#ffffffd8").within(s.safe_w(), 2);
            let (fa, fb) = (a.fit(u), b.fit(u));
            s.write(&a.at(x, y - fa.h / 2.0).enter("typewriter", "char", 1.0, 0.0).overlap(0.0).leave("fade", 0.4));
            s.write(&b.at(x, y + 26.0 * u + fb.h / 2.0).enter("typewriter", "char", 1.0, 0.9).overlap(0.0).leave("fade", 0.4));
        },
    ),
    t(
        "place-name",
        "Place name",
        "Documentary",
        "location city country coordinates travel map",
        5.0,
        &[("place", "Place", "Lisbon"), ("detail", "Detail", "38.7223 N, 9.1393 W"), ("color", "Colour", "#ffd166")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let a = text(s.text("place"), SERIF, 210.0).weight(400.0).lead(0.95).within(s.safe_w(), 2);
            let b = text(s.text("detail"), MONO, 30.0).weight(400.0).spaced(60.0).color(&c).within(s.safe_w(), 1);
            let (fa, fb) = (a.fit(u), b.fit(u));
            let (y, half) = (fa.h / 2.0 + 60.0 * u, fb.w / 2.0 + 30.0 * u);
            let wing = ((s.safe_w() / 2.0 - half).min(110.0 * u)).max(8.0);
            s.block("Left line", [-half - wing / 2.0, y], [wing, 2.0 * u], 0.0, &c, Grow::Right, 0.6, 0.8);
            s.block("Right line", [half + wing / 2.0, y], [wing, 2.0 * u], 0.0, &c, Grow::Left, 0.6, 0.8);
            s.write(&a.enter("mask_up", "char", 1.0, 0.0).overlap(85.0).leave("fade", 0.5));
            s.write(&b.at(0.0, y).enter("fade", "all", 0.8, 0.6).leave("fade", 0.4));
        },
    ),
    t(
        "year-card",
        "Year card",
        "Documentary",
        "history date time number archive",
        4.0,
        &[("from", "From year", "1900"), ("to", "To year", "1969"), ("text", "Text", "The summer everything changed")],
        |s| {
            let u = s.u;
            s.back("Background", "solid", map! { color: "#0c0b0a" }, 0.3);
            let (from, to) = (number(&s.text("from"), 1900.0), number(&s.text("to"), 1969.0));
            let line = text(s.text("text"), SERIF, 60.0).weight(400.0).italic().plain().color("#e6dccb").within(s.safe_w(), 3);
            let f = line.fit(u);
            let size = (s.safe_w() / 2.6).min(420.0 * u);
            let mut p = map! {
                font: SERIF, weight: 400.0, size: size, from: from, to: to, grouping: false, color: "#f4ecdf", shadow_color: "#00000000",
                anim_in: "fade", anim_by: "all", anim_in_time: s.t(0.5).max(1) as f64, anim_out: "fade", anim_out_time: s.t(0.5).max(1) as f64,
            };
            p.insert("progress".into(), s.run(0.0, 1.0, 0.1, 1.7, Ease::Bezier([0.2, 0.0, 0.1, 1.0])));
            let (y, len) = (-f.h / 2.0 - 20.0 * u, s.len);
            s.add("Year", "counter", p, map! { position: [0.0, y] }, 0, len);
            s.write(&line.at(0.0, y + size * 0.36 + 70.0 * u + f.h / 2.0).enter("fade", "word", 1.0, 1.4).leave("fade", 0.5));
        },
    ),
    t(
        "kinetic-words",
        "One word at a time",
        "Kinetic type",
        "fast words social hook big",
        4.0,
        &[("text", "Words", "Stop scrolling and watch this"), ("color", "Colour", "#ffe11a"), ("color2", "Second colour", "#ffffff")],
        |s| kinetic(s, ANTON, 400.0, "pop"),
    ),
    t(
        "kinetic-stack",
        "Stacked lines",
        "Kinetic type",
        "poster repeat outline big words",
        4.0,
        &[("text", "Text", "Louder"), ("color", "Colour", "#c6ff3d")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let base = text(s.text("text"), ANTON, 330.0).weight(400.0).upper().plain().lead(1.0).within(s.w * 0.92, 1);
            let f = base.fit(u);
            let step = f.size * 0.92;
            let n = ((s.h * 0.94 / step) as i32).clamp(3, 7) | 1;
            for i in 0..n {
                let row = i - n / 2;
                let t = base.clone().at(0.0, row as f64 * step);
                let wait = 0.09 * row.abs() as f64;
                let side = if row % 2 == 0 { "slide_left" } else { "slide_right" };
                let t = if row == 0 { t.color(&c) } else { t.color("#ffffff").with(map! { stroke_only: true, stroke: 3.0 * u, stroke_color: "#ffffffb0" }) };
                s.write(&t.enter(side, "char", 0.7, wait).overlap(85.0).leave("fade", 0.3));
            }
        },
    ),
    t(
        "kinetic-block",
        "Poster block",
        "Kinetic type",
        "justified lines headline fill width",
        4.0,
        &[("text", "Lines", "Make\nsomething\nworth keeping"), ("color", "Colour", "#ffffff"), ("color2", "Second colour", "#ff6b35")],
        |s| {
            let (u, c, c2) = (s.u, s.color("color"), s.color("color2"));
            let whole = s.text("text");
            let list = lines(&whole, 5);
            let width = s.safe_w();
            let rows: Vec<(Text, Fit)> = list
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let t = text(l.as_str(), ANTON, 620.0).weight(400.0).upper().plain().color(if i % 2 == 1 { &c2 } else { &c }).within(width, 1);
                    let f = t.fit(u);
                    (t, f)
                })
                .collect();
            let gap = 26.0 * u;
            let total = rows.iter().map(|r| r.1.size * 0.86 + gap).sum::<f64>() - gap;
            let k = (s.h * 0.84 / total).min(1.0);
            let mut y = -total * k / 2.0;
            for (i, (t, f)) in rows.into_iter().enumerate() {
                let h = f.size * 0.86 * k;
                let t = Text { size: f.size * k / u, ..t };
                s.write(&t.at(0.0, y + h / 2.0).enter("mask_up", "all", 0.7, 0.12 * i as f64).leave("mask_down", 0.35));
                y += h + gap * k;
            }
        },
    ),
    t(
        "kinetic-typing",
        "Typing",
        "Kinetic type",
        "typewriter cursor question search",
        5.0,
        &[("text", "Text", "What would you build with an extra hour a day?")],
        |s| {
            let line = text(s.text("text"), SANS, 82.0).weight(600.0).left().lead(1.2).spaced(-15.0).within(s.safe_w(), 5);
            let f = line.fit(s.u);
            let time = (line.text.chars().count() as f64 * 0.05).clamp(0.6, 6.0);
            let x = if f.lines > 1 { -s.safe_w() / 2.0 } else { -f.w / 2.0 };
            s.write(&line.at(x, 0.0).enter("typewriter", "char", time, 0.0).overlap(0.0).leave("fade", 0.4));
        },
    ),
    t("kinetic-wave", "Wave", "Kinetic type", "letters bounce playful fun", 4.0, &[("text", "Text", "Good morning"), ("color", "Colour", "#ffcf33")], |s| {
        let line = text(s.text("text"), SYNE, 170.0).weight(800.0).lead(1.02).color(s.color("color")).within(s.safe_w(), 3);
        s.write(&line.enter("wave", "char", 1.2, 0.0).overlap(80.0).leave("wave", 0.7));
    }),
    t(
        "quote-serif",
        "Serif quote",
        "Quotes",
        "saying citation author words book",
        6.0,
        &[("quote", "Quote", "We do not remember days, we remember moments."), ("author", "Author", "Cesare Pavese"), ("color", "Colour", "#ffd9a0")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let q = text(s.text("quote"), SERIF, 92.0).weight(400.0).lead(1.12).within(s.safe_w().min(1350.0 * u), 6);
            let f = q.fit(u);
            let a = text(s.text("author"), SANS, 28.0).weight(500.0).upper().spaced(200.0).color(&c).within(s.safe_w(), 1);
            s.write(
                &text("\u{201c}", SERIF, 260.0)
                    .weight(400.0)
                    .color(alpha(&c, 0.9))
                    .at(0.0, -f.h / 2.0 - 20.0 * u)
                    .enter("scale", "all", 0.8, 0.0)
                    .leave("fade", 0.4),
            );
            s.write(&q.at(0.0, 30.0 * u).enter("fade", "word", 2.0, 0.2).overlap(75.0).leave("fade", 0.6));
            s.write(&a.at(0.0, 30.0 * u + f.h / 2.0 + 78.0 * u).enter("fade", "all", 0.8, 1.6).leave("fade", 0.5));
        },
    ),
    t(
        "quote-card",
        "Quote card",
        "Quotes",
        "saying testimonial review customer box",
        6.0,
        &[("quote", "Quote", "It saved us two days on the first project."), ("author", "Author", "Priya N., producer"), ("color", "Colour", "#ff7a59")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let max = s.safe_w().min(1150.0 * u) - 140.0 * u;
            let q = text(s.text("quote"), SANS, 58.0).weight(600.0).left().plain().color("#15161a").lead(1.22).spaced(-10.0).within(max, 6);
            let a = text(s.text("author"), SANS, 30.0).weight(500.0).left().plain().color("#5b5f68").within(max, 1);
            let (f, g) = (q.fit(u), a.fit(u));
            let (w, h) = (max + 140.0 * u, f.h + g.h + 190.0 * u);
            let x = -max / 2.0;
            s.block("Card", [0.0, 0.0], [w, h], 26.0 * u, "#ffffff", Grow::Pop, 0.0, 0.5);
            s.block("Bar", [x + 32.0 * u, h / 2.0 - 70.0 * u - g.h - 30.0 * u], [64.0 * u, 6.0 * u], 3.0 * u, &c, Grow::Left, 0.6, 0.6);
            s.write(&q.at(x, -h / 2.0 + 72.0 * u + f.h / 2.0).enter("rise", "word", 1.0, 0.3).overlap(80.0).leave("fade", 0.25));
            s.write(&a.at(x, h / 2.0 - 60.0 * u - g.h / 2.0).enter("fade", "all", 0.6, 0.9).leave("fade", 0.25));
        },
    ),
    t(
        "quote-side",
        "Side line quote",
        "Quotes",
        "saying statement documentary narration",
        6.0,
        &[("quote", "Quote", "Every map leaves something out."), ("color", "Colour", "#ffffff")],
        |s| {
            let (u, x, c) = (s.u, s.left(), s.color("color"));
            let q = text(s.text("quote"), PLAYFAIR, 72.0).weight(500.0).italic().left().lead(1.28).within((s.w * 0.72).min(s.safe_w() - 50.0 * u), 6);
            let f = q.fit(u);
            s.block("Line", [x + 3.0 * u, 0.0], [6.0 * u, f.h + 70.0 * u], 0.0, &c, Grow::Top, 0.0, 0.9);
            s.write(&q.at(x + 48.0 * u, 0.0).enter("fade", "line", 1.4, 0.3).overlap(50.0).leave("fade", 0.6));
        },
    ),
    t(
        "countdown-ring",
        "Ring countdown",
        "Countdowns",
        "timer numbers start circle",
        5.0,
        &[("from", "Start number", "5"), ("color", "Colour", "#ff4b5c")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let n = (number(&s.text("from"), 5.0).round() as i64).clamp(1, 30).min(s.len);
            let d = 520.0 * u;
            let step = s.len as f64 / n as f64;
            let mut p = map! { style: "ring", color: c.as_str(), track: "#ffffff28", size: [d, d] };
            // The ring empties once for every number.
            let cut: Vec<i64> = (0..=n).map(|i| (i as f64 * step).round() as i64).collect();
            let runs: Vec<_> = (0..n as usize).flat_map(|i| [(cut[i], 1.0, Ease::Linear), ((cut[i + 1] - 1).max(cut[i]), 0.02, Ease::Hold)]).collect();
            p.insert("progress".into(), keys(&dedup(runs)));
            let len = s.len;
            s.add("Ring", "progress", p, map! {}, 0, len);
            for i in 0..n as usize {
                let t = text((n - i as i64).to_string(), SANS, 300.0).weight(800.0).enter("pop", "all", 0.28, 0.0).leave("none", 0.1);
                s.write_span(Some(1), &t, cut[i], cut[i + 1]);
            }
        },
    ),
    t("countdown-film", "Film leader countdown", "Countdowns", "old cinema academy start vintage", 5.0, &[("from", "Start number", "5")], |s| {
        let u = s.u;
        let n = (number(&s.text("from"), 5.0).round() as i64).clamp(1, 12).min(s.len);
        let len = s.len;
        s.add("Paper", "solid", map! { color: "#b9b2a0" }, map! {}, 0, len);
        let step = s.len as f64 / n as f64;
        let cut: Vec<i64> = (0..=n).map(|i| (i as f64 * step).round() as i64).collect();
        let (w, h) = (s.w, s.h);
        let reach = w.hypot(h);
        // A hand turns once for every number and leaves the paper darker behind it.
        let mut sweep = map! { style: "ring", color: "#00000030", track: "#00000000", size: [reach, reach] };
        let runs: Vec<_> = (0..n as usize).flat_map(|i| [(cut[i], 0.0, Ease::Linear), ((cut[i + 1] - 1).max(cut[i]), 1.0, Ease::Hold)]).collect();
        sweep.insert("progress".into(), keys(&dedup(runs.clone())));
        let mut hand = map! { color: "#1b1916", from: [0.0, 0.0], to: [0.0, -reach / 2.0], width: 5.0 * u };
        hand.insert("start".into(), Param::from(0.0));
        let turn = keys(&dedup(runs.iter().map(|(t, v, e)| (*t, v * 360.0, *e)).collect()));
        for (name, from, to) in [("Across", [-w / 2.0, 0.0], [w / 2.0, 0.0]), ("Down", [0.0, -h / 2.0], [0.0, h / 2.0])] {
            s.add(name, "line", map! { color: "#1b1916", from: from, to: to, width: 4.0 * u }, map! {}, 0, len);
        }
        s.add("Hand", "line", hand, [("rotation".to_string(), turn)].into(), 0, len);
        for (name, d) in [("Outer circle", 700.0), ("Inner circle", 620.0)] {
            s.add(name, "ellipse", map! { color: "#00000000", size: [d * u, d * u], stroke: 8.0 * u, stroke_color: "#f2ecdb" }, map! {}, 0, len);
        }
        let top = s.out.len();
        for i in 0..n as usize {
            let t = text((n - i as i64).to_string(), OSWALD, 460.0).weight(700.0).plain().color("#1b1916").enter("none", "all", 0.1, 0.0).leave("none", 0.1);
            s.write_span(Some(top), &t, cut[i], cut[i + 1]);
        }
    }),
    t(
        "countdown-timer",
        "Timer bar",
        "Countdowns",
        "clock seconds quiz challenge workout",
        10.0,
        &[("label", "Label", "Time left"), ("color", "Colour", "#36d399")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let (w, y, len) = (s.safe_w().min(1100.0 * u), if s.tall() { -s.h * 0.3 } else { s.h * 0.33 }, s.len);
            let seconds = len as f64 / s.fps;
            let mut bar = map! { style: "bar", color: c.as_str(), track: "#ffffff38", size: [w, 16.0 * u] };
            bar.insert("progress".into(), keys(&[(0, 1.0, Ease::Linear), (len - 1, 0.0, Ease::Linear)]));
            s.add("Bar", "progress", bar, map! { position: [0.0, y] }, 0, len);
            s.write(&text(s.text("label"), SANS, 34.0).weight(500.0).left().at(-w / 2.0, y - 46.0 * u).within(w * 0.6, 1).enter("fade", "all", 0.4, 0.0));
            let mut p = map! {
                font: MONO, weight: 600.0, size: 54.0 * u, from: seconds, to: 0.0, decimals: if seconds < 20.0 { 1.0 } else { 0.0 }, align: "right",
                shadow_color: "#00000080", shadow_blur: 20.0 * u,
            };
            p.insert("progress".into(), keys(&[(0, 0.0, Ease::Linear), (len - 1, 1.0, Ease::Linear)]));
            let digits = format!("{:.*}", if seconds < 20.0 { 1 } else { 0 }, seconds).len() as f64;
            s.add("Seconds", "counter", p, map! { position: [w / 2.0 - digits * 0.6 * 54.0 * u / 2.0, y - 50.0 * u] }, 0, len);
        },
    ),
    t(
        "chapter-number",
        "Numbered chapter",
        "Chapters",
        "part section big number",
        4.0,
        &[("number", "Number", "02"), ("title", "Title", "Into the valley"), ("color", "Colour", "#ff9f45")],
        |s| {
            let (u, x, c) = (s.u, s.left(), s.color("color"));
            let n = text(s.text("number"), SERIF, 300.0).weight(400.0).left().color(&c).within(s.safe_w(), 1);
            let t = text(s.text("title"), SANS, 74.0).weight(600.0).left().spaced(-10.0).lead(1.1).within(s.safe_w(), 3);
            let (a, b) = (n.fit(u), t.fit(u));
            let h = a.h + 56.0 * u + b.h;
            s.write(&n.at(x, -h / 2.0 + a.h / 2.0).enter("mask_up", "char", 0.9, 0.0).leave("mask_down", 0.4));
            s.write(&t.at(x, h / 2.0 - b.h / 2.0).enter("rise", "word", 0.8, 0.35).leave("fade", 0.4));
        },
    ),
    t(
        "chapter-corner",
        "Corner chapter mark",
        "Chapters",
        "part section small label tutorial",
        4.0,
        &[("number", "Number", "02"), ("title", "Title", "Set up the camera"), ("color", "Colour", "#ffffff")],
        |s| {
            let (u, x, c) = (s.u, s.left(), s.color("color"));
            let y = -s.h / 2.0 + if s.tall() { s.h * 0.12 } else { s.h * 0.11 };
            let n = text(s.text("number"), MONO, 32.0).weight(600.0).left().color(&c).within(s.safe_w() * 0.3, 1);
            let a = n.fit(u);
            s.write(&n.at(x, y).enter("fade", "all", 0.4, 0.0).leave("fade", 0.3));
            s.block("Line", [x + a.w + 60.0 * u, y], [80.0 * u, 2.5 * u], 0.0, &c, Grow::Left, 0.15, 0.6);
            let left = x + a.w + 120.0 * u;
            s.write(
                &text(s.text("title"), SANS, 32.0)
                    .weight(500.0)
                    .left()
                    .at(left, y)
                    .within(s.w / 2.0 - left - s.w * 0.05, 1)
                    .enter("mask_up", "all", 0.6, 0.4)
                    .leave("fade", 0.3),
            );
        },
    ),
    t(
        "chapter-colour",
        "Full colour chapter",
        "Chapters",
        "part section card background wipe",
        3.5,
        &[("number", "Number", "Chapter 3"), ("title", "Title", "The market at dawn"), ("color", "Colour", "#f25f3a")],
        |s| {
            let (u, c, w, h) = (s.u, s.color("color"), s.w, s.h);
            s.block("Second colour", [0.0, 0.0], [w + 4.0, h + 4.0], 0.0, &shade(&c, 0.55), Grow::Bottom, 0.0, 0.7);
            s.block("Colour", [0.0, 0.0], [w + 4.0, h + 4.0], 0.0, &c, Grow::Bottom, 0.12, 0.7);
            let ink = ink_on(&c);
            let n = text(s.text("number"), MONO, 34.0).weight(500.0).plain().color(ink).within(s.safe_w(), 1);
            let t = text(s.text("title"), SYNE, 130.0).weight(700.0).plain().color(ink).lead(1.02).within(s.safe_w(), 3);
            let a = t.fit(u);
            s.write(&n.at(0.0, -a.h / 2.0 - 70.0 * u).enter("fade", "all", 0.5, 0.6).leave("fade", 0.25));
            s.write(&t.enter("mask_up", "line", 0.8, 0.5).leave("fade", 0.3));
        },
    ),
    t(
        "step",
        "Tutorial step",
        "Chapters",
        "how to instruction recipe pill number",
        5.0,
        &[("step", "Step", "Step 1"), ("text", "Text", "Whisk the eggs until pale"), ("color", "Colour", "#2dbf7f")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let y = s.low();
            let n = text(s.text("step"), SANS, 32.0).weight(700.0).plain().color(ink_on(&c)).within(s.safe_w() * 0.5, 1);
            let t = text(s.text("text"), SANS, 48.0).weight(600.0).plain().color("#15161a").lead(1.2).within(s.safe_w() - 90.0 * u, 3);
            let (a, b) = (n.fit(u), t.fit(u));
            let (w, h, pw, ph) = (b.w + 90.0 * u, b.h + 74.0 * u, a.w + 52.0 * u, a.h + 34.0 * u);
            s.block("Card", [0.0, y], [w, h], 20.0 * u, "#ffffff", Grow::Pop, 0.0, 0.45);
            s.block("Tag", [0.0, y - h / 2.0], [pw, ph], ph / 2.0, &c, Grow::Pop, 0.2, 0.4);
            s.write(&n.at(0.0, y - h / 2.0).enter("fade", "all", 0.25, 0.35).leave("fade", 0.2));
            s.write(&t.at(0.0, y + 6.0 * u).enter("rise", "word", 0.6, 0.25).leave("fade", 0.2));
        },
    ),
    t(
        "end-credits",
        "Rolling credits",
        "End cards",
        "scroll cast crew names finish",
        14.0,
        &[
            ("title", "Title", "The last harbour"),
            (
                "text",
                "Credits, one per line",
                "Directed by: Ines Moreau\nWritten by: Tomas Lind\nCamera: Aiko Mori\nSound: Dele Adeyemi\nEdited by: Rosa Vidal\nMusic: Jonas Weber",
            ),
            ("thanks", "Last line", "Thank you for watching"),
        ],
        |s| {
            let u = s.u;
            s.back("Black", "solid", map! { color: "#000000" }, 0.5);
            let whole = s.text("text");
            let rows = lines(&whole, 80);
            let len = s.len;
            // Roles and names sit in two columns on one long sheet that moves up as a whole.
            let split: Vec<(String, String)> =
                rows.iter().map(|r| r.split_once(':').map_or((String::new(), r.clone()), |(a, b)| (a.trim().into(), b.trim().into()))).collect();
            let size = (34.0 * u).min(s.w * 0.031);
            let lead = 1.9;
            let sheet = split.len() as f64 * size * lead;
            let title = text(s.text("title"), SERIF, 110.0).weight(400.0).plain().within(s.safe_w(), 2).lead(1.0);
            let f = title.fit(u);
            let total = f.h + 170.0 * u + sheet;
            let (start, stop) = (s.h / 2.0 + f.h, -s.h / 2.0 - total + f.h / 2.0);
            let gone = (len as f64 * 0.82) as i64;
            let roll = |dy: f64| keys(&[(0, [0.0, start + dy], Ease::Linear), (gone.max(1), [0.0, stop + dy], Ease::Linear)]);
            let (p, _) = s.params(&title.clone().enter("none", "all", 0.1, 0.0).leave("none", 0.1), f, len);
            s.add("Title", "title", p, [("position".to_string(), roll(0.0))].into(), 0, len);
            let below = f.h / 2.0 + 170.0 * u + sheet / 2.0;
            let gap = 28.0 * u;
            let col = s.w * 0.42;
            for (name, side, pick) in [("Roles", Side::Right, 0), ("Names", Side::Left, 1)] {
                let body = split.iter().map(|r| if pick == 0 { r.0.as_str() } else { r.1.as_str() }).collect::<Vec<_>>().join("\n");
                if body.trim().is_empty() {
                    continue;
                }
                let alone = split.iter().all(|r| r.0.is_empty());
                let t = Text { side: if alone { Side::Center } else { side }, ..text(body, SANS, size / u) }
                    .weight(if pick == 0 { 300.0 } else { 600.0 })
                    .lead(lead)
                    .plain()
                    .within(if alone { s.safe_w() } else { col }, usize::MAX)
                    .enter("none", "all", 0.1, 0.0)
                    .leave("none", 0.1);
                let wide = if alone { s.safe_w() } else { col };
                let fit = Fit { size, w: wide, h: sheet, lines: split.len(), wrap: wide };
                let (p, _) = s.params(&t, fit, len);
                let x = if alone {
                    0.0
                } else if pick == 0 {
                    -col / 2.0 - gap / 2.0
                } else {
                    col / 2.0 + gap / 2.0
                };
                let k = roll(below);
                let k = Param {
                    keys: k
                        .keys
                        .into_iter()
                        .map(|mut key| {
                            key.v = [x, key.v.list()[1]].into();
                            key
                        })
                        .collect(),
                    ..k
                };
                s.add(name, "title", p, [("position".to_string(), k)].into(), 0, len);
            }
            let last = (len as f64 * 0.8) as i64;
            s.write_span(
                None,
                &text(s.text("thanks"), SERIF, 64.0).weight(400.0).italic().plain().within(s.safe_w(), 2).enter("fade", "all", 0.8, 0.0).leave("fade", 0.6),
                last,
                len,
            );
        },
    ),
    t(
        "end-thanks",
        "Thanks for watching",
        "End cards",
        "finish subscribe goodbye channel",
        6.0,
        &[("title", "Title", "Thanks for watching"), ("handle", "Handle", "@studionotes"), ("color", "Colour", "#ff5c8a"), ("color2", "Background", "#141320")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            s.back("Background", "solid", map! { color: s.color("color2") }, 0.35);
            let t = text(s.text("title"), SYNE, 120.0).weight(700.0).plain().lead(1.02).color("#ffffff").within(s.safe_w(), 3);
            let h = text(s.text("handle"), SANS, 40.0).weight(600.0).plain().color(ink_on(&c)).within(s.safe_w() - 70.0 * u, 1);
            let (a, b) = (t.fit(u), h.fit(u));
            let (w, ph) = (b.w + 70.0 * u, b.h + 46.0 * u);
            let y = -50.0 * u;
            s.write(&t.at(0.0, y).enter("mask_up", "word", 0.9, 0.2).leave("fade", 0.4));
            s.block("Pill", [0.0, y + a.h / 2.0 + 100.0 * u], [w, ph], ph / 2.0, &c, Grow::Pop, 0.7, 0.5);
            s.write(&h.at(0.0, y + a.h / 2.0 + 100.0 * u).enter("fade", "all", 0.3, 0.95).leave("fade", 0.25));
        },
    ),
    t(
        "end-next",
        "Next videos",
        "End cards",
        "finish suggested playlist frames channel",
        10.0,
        &[("title", "Title", "Watch next"), ("color", "Colour", "#ffcf33")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            s.back("Background", "gradient", map! { shape: "linear", color: "#17181d", color2: "#0b0c0f", angle: 90.0 }, 0.35);
            let tall = s.h > s.w * 0.9;
            let w = if tall { (s.w * 0.7).min(s.h * 0.42) } else { s.w * 0.36 };
            let h = w * 9.0 / 16.0;
            let head = text(s.text("title"), SANS, 72.0).weight(700.0).plain().within(s.safe_w(), 1);
            let top = if tall { -h - 100.0 * u } else { -h / 2.0 - 90.0 * u };
            s.write(&head.at(0.0, top - 10.0 * u).enter("rise", "word", 0.7, 0.2).leave("fade", 0.4));
            for i in 0..2 {
                let side = i as f64 * 2.0 - 1.0;
                let at = if tall { [0.0, side * (h / 2.0 + 24.0 * u) + 30.0 * u] } else { [side * (w / 2.0 + 30.0 * u), 30.0 * u] };
                let p =
                    map! { color: "#ffffff12", size: [w, h], radius: 18.0 * u, stroke: 4.0 * u, stroke_color: if i == 0 { c.as_str() } else { "#ffffff66" } };
                s.shape("Video place", "rectangle", p, at, [w, h], Grow::Pop, 0.35 + 0.15 * i as f64, 0.5, 0.0);
            }
        },
    ),
    t(
        "social-handle",
        "Social handle",
        "Social",
        "username follow profile instagram pill",
        4.0,
        &[("handle", "Handle", "@mayaunderwater"), ("detail", "Detail", "New film every Friday"), ("color", "Colour", "#ff4f7b")],
        |s| {
            let (u, y, c) = (s.u, s.low(), s.color("color"));
            let h = text(s.text("handle"), SANS, 44.0).weight(700.0).left().plain().color("#15161a").within(s.safe_w() - 190.0 * u, 1);
            let d = text(s.text("detail"), SANS, 26.0).weight(500.0).left().plain().color("#6a6e78").within(s.safe_w() - 190.0 * u, 1);
            let (a, b) = (h.fit(u), d.fit(u));
            let (tall, r) = (118.0 * u, 88.0 * u);
            let w = a.w.max(b.w) + r + 74.0 * u;
            let x = -w / 2.0;
            s.block("Pill", [0.0, y], [w, tall], tall / 2.0, "#ffffff", Grow::Pop, 0.0, 0.45);
            let at = [x + tall / 2.0, y];
            s.shape("Circle", "ellipse", map! { color: c.as_str(), size: [r, r] }, at, [r, r], Grow::Pop, 0.2, 0.45, 0.1);
            let first = s.text("handle").trim_start_matches('@').chars().next().unwrap_or('v').to_uppercase().to_string();
            s.write(&text(first, SANS, 46.0).weight(700.0).plain().color(ink_on(&c)).at(at[0], at[1]).enter("fade", "all", 0.25, 0.4).leave("fade", 0.2));
            let left = x + tall / 2.0 + r / 2.0 + 26.0 * u;
            s.write(&h.at(left, y - 18.0 * u).enter("rise", "all", 0.45, 0.35).leave("fade", 0.2));
            s.write(&d.at(left, y + 28.0 * u).enter("rise", "all", 0.45, 0.45).leave("fade", 0.2));
        },
    ),
    t(
        "subscribe",
        "Subscribe button",
        "Social",
        "youtube channel button click press follow",
        4.5,
        &[("before", "Before the click", "Subscribe"), ("after", "After the click", "Subscribed"), ("color", "Colour", "#ff2d2d")],
        |s| {
            let (u, y, c, len) = (s.u, s.low(), s.color("color"), s.len);
            let a = text(s.text("before"), SANS, 48.0).weight(700.0).plain().color(ink_on(&c)).within(s.safe_w() * 0.7, 1);
            let b = text(s.text("after"), SANS, 48.0).weight(700.0).plain().color("#3b3e45").within(s.safe_w() * 0.7, 1);
            let (fa, fb) = (a.fit(u), b.fit(u));
            let size = [fa.w.max(fb.w) + 100.0 * u, 112.0 * u];
            let click = s.t(1.9).clamp(1, (len - 1).max(1));
            let dip = s.t(0.12).max(1);
            // Both buttons give way to the pointer at the same moment.
            let press = |from: i64, first: bool| {
                let end = if first { click } else { len - 1 } - from;
                if first {
                    let inn = s.t(0.45).clamp(1, (end / 2).max(1));
                    keys(&[
                        (0, [0.0, 0.0], OVER),
                        (inn, [100.0, 100.0], Ease::Hold),
                        ((end - dip).max(inn), [100.0, 100.0], Ease::EaseIn),
                        (end.max(inn), [90.0, 90.0], Ease::Linear),
                    ])
                } else {
                    let out = s.t(0.3).max(1);
                    let up = dip.min((end / 2).max(1));
                    keys(&[
                        (0, [90.0, 90.0], OVER),
                        (up, [100.0, 100.0], Ease::Hold),
                        ((end - out).max(up), [100.0, 100.0], LEAVE),
                        (end.max(up), [0.0, 0.0], Ease::Linear),
                    ])
                }
            };
            let (one, two) = (press(0, true), press(click, false));
            let place = |k: &Param| vv_core::ParamMap::from([("position".to_string(), Param::from([0.0, y])), ("scale".to_string(), k.clone())]);
            let (m1, m2) = (place(&one), place(&two));
            s.add_on(0, "Button", "rectangle", map! { color: c.as_str(), size: size, radius: 16.0 * u }, m1.clone(), 0, click);
            if click < len {
                s.add_on(0, "Button, pressed", "rectangle", map! { color: "#e6e7ea", size: size, radius: 16.0 * u }, m2.clone(), click, len);
            }
            let still = |s: &Stage, t: Text, f: Fit, n: i64| s.params(&t.enter("none", "all", 0.1, 0.0).leave("none", 0.1), f, n).0;
            let (p1, p2) = (still(s, a, fa, click), still(s, b, fb, (len - click).max(1)));
            s.add_on(1, "Before", "title", p1, m1, 0, click);
            if click < len {
                s.add_on(1, "After", "title", p2, m2, click, len);
            }
            let arrow = "M0,0 L0,64 L15,50 L25,73 L36,68 L26,46 L47,46 Z";
            let (from, to) = ([size[0] * 0.9, 330.0 * u], [size[0] * 0.24, 8.0 * u]);
            let come = s.t(0.8);
            let path = [
                ("position".to_string(), keys(&[(0, [from[0], y + from[1]], GLIDE), ((click - come).max(1), [to[0], y + to[1]], Ease::Linear)])),
                ("scale".to_string(), Param::from([130.0 * u, 130.0 * u])),
            ]
            .into();
            let leave = (click + s.t(0.7)).min(len);
            s.add("Pointer", "path", map! { color: "#ffffff", path: arrow, stroke: 4.0, stroke_color: "#111111" }, path, come, leave);
        },
    ),
    t(
        "comment",
        "Comment bubble",
        "Social",
        "message chat reply question bubble",
        4.5,
        &[("name", "Name", "jonas_w"), ("text", "Comment", "Wait, how did you film this part?"), ("color", "Colour", "#6c5cff")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let y = if s.tall() { -s.h * 0.12 } else { -s.h * 0.2 };
            let max = s.safe_w().min(900.0 * u) - 190.0 * u;
            let n = text(s.text("name"), SANS, 28.0).weight(600.0).left().plain().color("#7a7e88").within(max, 1);
            let t = text(s.text("text"), SANS, 44.0).weight(600.0).left().plain().color("#15161a").lead(1.22).within(max, 5);
            let (a, b) = (n.fit(u), t.fit(u));
            let (w, h) = (b.w.max(a.w) + 190.0 * u, a.h + b.h + 100.0 * u);
            let x = -w / 2.0;
            s.block("Bubble", [0.0, y], [w, h], 32.0 * u, "#ffffff", Grow::Pop, 0.0, 0.45);
            let at = [x + 76.0 * u, y - h / 2.0 + 78.0 * u];
            s.shape("Picture", "ellipse", map! { color: c.as_str(), size: [84.0 * u, 84.0 * u] }, at, [84.0 * u, 84.0 * u], Grow::Pop, 0.2, 0.4, 0.1);
            let first = s.text("name").trim_start_matches('@').chars().next().unwrap_or('v').to_uppercase().to_string();
            s.write(&text(first, SANS, 42.0).weight(700.0).plain().color(ink_on(&c)).at(at[0], at[1]).enter("fade", "all", 0.25, 0.35).leave("fade", 0.2));
            s.write(&n.at(x + 144.0 * u, y - h / 2.0 + 38.0 * u + a.h / 2.0).enter("fade", "all", 0.4, 0.3).leave("fade", 0.2));
            s.write(&t.at(x + 144.0 * u, y + h / 2.0 - 38.0 * u - b.h / 2.0).enter("rise", "word", 0.6, 0.35).overlap(80.0).leave("fade", 0.2));
        },
    ),
    t(
        "link-pill",
        "Link pill",
        "Social",
        "website address url call to action button",
        4.0,
        &[("text", "Text", "Read the full story"), ("link", "Link", "example.com/harbour"), ("color", "Colour", "#ffffff")],
        |s| {
            let (u, y, c) = (s.u, s.low(), s.color("color"));
            let t = text(s.text("text"), SANS, 34.0).weight(500.0).within(s.safe_w(), 1);
            let l = text(s.text("link"), SANS, 46.0).weight(700.0).plain().left().color(ink_on(&c)).within(s.safe_w() - 190.0 * u, 1);
            let f = l.fit(u);
            let (w, h) = (f.w + 180.0 * u, 108.0 * u);
            s.write(&t.at(0.0, y - h / 2.0 - 42.0 * u).enter("fade", "all", 0.5, 0.25).leave("fade", 0.3));
            s.block("Pill", [0.0, y], [w, h], h / 2.0, &c, Grow::Wide, 0.0, 0.6);
            s.write(&l.at(-w / 2.0 + 50.0 * u, y).enter("mask_up", "all", 0.5, 0.3).leave("fade", 0.2));
            let mut p = map! { color: ink_on(&c), to: [26.0 * u, 0.0], from: [-26.0 * u, 0.0], width: 6.0 * u, arrow: true };
            p.insert("end".into(), s.run(0.0, 1.0, 0.0, 0.5, GLIDE));
            let (a, b, x) = (s.t(0.5), s.len, w / 2.0 - 70.0 * u);
            let mut m = fade_out(s, map! {}, b - a, 0.2);
            m.insert("position".into(), expr([x, y], format!("value + (index == 0 ? max(0, sin(time * 5)) * {:.1} : 0)", 8.0 * u)));
            s.add("Arrow", "line", p, m, a, b);
        },
    ),
    t(
        "news-headline",
        "News headline",
        "News",
        "breaking bar report broadcast television",
        7.0,
        &[
            ("tag", "Tag", "Breaking"),
            ("headline", "Headline", "Storm closes the northern ferry route"),
            ("detail", "Detail", "Services expected to resume on Thursday"),
            ("color", "Colour", "#d3121f"),
        ],
        |s| {
            let (u, c, w) = (s.u, s.color("color"), s.w * 0.9);
            let x = -w / 2.0;
            let head = text(s.text("headline"), OSWALD, 62.0).weight(600.0).left().plain().color("#111214").lead(1.18).within(w - 60.0 * u, 2);
            let det = text(s.text("detail"), SANS, 32.0).weight(500.0).left().plain().within(w - 60.0 * u, 1);
            let tag = text(s.text("tag"), SANS, 30.0).weight(800.0).left().upper().spaced(60.0).plain().color(ink_on(&c)).within(w * 0.6, 1);
            let (a, b, g) = (head.fit(u), det.fit(u), tag.fit(u));
            let (h1, h2, h3) = (a.h + 56.0 * u, b.h + 38.0 * u, g.h + 32.0 * u);
            let bottom = if s.tall() { s.h * 0.27 } else { s.h * 0.43 };
            let (y2, y1) = (bottom - h2 / 2.0, bottom - h2 - h1 / 2.0);
            let y3 = y1 - h1 / 2.0 - h3 / 2.0;
            s.block("Detail bar", [0.0, y2], [w, h2], 0.0, "#15171c", Grow::Left, 0.2, 0.7);
            s.block("Headline bar", [0.0, y1], [w, h1], 0.0, "#ffffff", Grow::Left, 0.08, 0.7);
            s.block("Tag", [x + (g.w + 48.0 * u) / 2.0, y3], [g.w + 48.0 * u, h3], 0.0, &c, Grow::Left, 0.0, 0.5);
            s.write(&tag.at(x + 24.0 * u, y3).enter("fade", "all", 0.3, 0.3).leave("fade", 0.2));
            s.write(&head.at(x + 30.0 * u, y1).enter("mask_up", "line", 0.6, 0.4).leave("fade", 0.25));
            s.write(&det.at(x + 30.0 * u, y2).enter("fade", "all", 0.5, 0.65).leave("fade", 0.25));
        },
    ),
    t(
        "news-ticker",
        "News ticker",
        "News",
        "scroll strip crawl bottom line market",
        12.0,
        &[
            ("tag", "Tag", "Live"),
            ("text", "Text", "Ferries return on Thursday   |   Record crowd at the winter market   |   New tram line opens in May"),
            ("color", "Colour", "#d3121f"),
        ],
        |s| {
            let (u, c, w, len) = (s.u, s.color("color"), s.w, s.len);
            let (h, y) = (76.0 * u, if s.tall() { s.h * 0.3 } else { s.h / 2.0 - 76.0 * u });
            s.block("Strip", [0.0, y], [w + 4.0, h], 0.0, "#101217", Grow::Bottom, 0.0, 0.5);
            let line = text(s.text("text").replace('\n', "   |   "), SANS, 36.0).weight(500.0).plain().within(f64::MAX, 1);
            let f = line.fit(u);
            let (p, _) = s.params(&line.clone().enter("none", "all", 0.1, 0.0).leave("fade", 0.3), f, len);
            let from = s.t(0.3).min(len - 1);
            let (a, b) = (w / 2.0 + f.w / 2.0, -w / 2.0 - f.w / 2.0);
            // Reading speed, not longer than the clip needs to show everything once.
            let speed = (a - b) / ((len - from) as f64 / s.fps).max(0.1);
            let k = keys(&[(0, [a, y], Ease::Linear), ((len - from - 1).max(1), [a - speed * (len - from) as f64 / s.fps, y], Ease::Linear)]);
            s.add("Text", "title", p, [("position".to_string(), k)].into(), from, len);
            let tag = text(s.text("tag"), SANS, 32.0).weight(800.0).upper().spaced(60.0).plain().color(ink_on(&c)).within(w * 0.3, 1);
            let g = tag.fit(u);
            let tw = g.w + 60.0 * u;
            s.block("Tag", [-w / 2.0 + tw / 2.0, y], [tw, h], 0.0, &c, Grow::Left, 0.2, 0.5);
            s.write(&tag.at(-w / 2.0 + tw / 2.0, y).enter("fade", "all", 0.3, 0.45).leave("fade", 0.2));
        },
    ),
    t(
        "live-location",
        "Live location",
        "News",
        "report place time corner dot broadcast",
        6.0,
        &[("tag", "Tag", "Live"), ("place", "Place", "Bergen harbour"), ("color", "Colour", "#ff2d3a")],
        |s| {
            let (u, x, c) = (s.u, s.left(), s.color("color"));
            let y = -s.h / 2.0 + if s.tall() { s.h * 0.12 } else { s.h * 0.1 };
            let tag = text(s.text("tag"), SANS, 30.0).weight(800.0).left().upper().spaced(80.0).plain().color(ink_on(&c)).within(s.safe_w() * 0.4, 1);
            let place = text(s.text("place"), SANS, 32.0).weight(600.0).left().plain();
            let a = tag.fit(u);
            let place = place.within(s.safe_w() - a.w - 150.0 * u, 1);
            let b = place.fit(u);
            let (h, w1, w2) = (62.0 * u, a.w + 76.0 * u, b.w + 48.0 * u);
            s.block("Place", [x + w1 + w2 / 2.0, y], [w2, h], 0.0, "#101217e0", Grow::Left, 0.2, 0.5);
            s.block("Tag", [x + w1 / 2.0, y], [w1, h], 0.0, &c, Grow::Left, 0.0, 0.45);
            let (from, len) = (s.t(0.3), s.len);
            let dot = [("position".to_string(), Param::from([x + 30.0 * u, y])), ("opacity".to_string(), blink(0.8))].into();
            s.add("Dot", "ellipse", map! { color: ink_on(&c), size: [18.0 * u, 18.0 * u] }, dot, from, len - s.t(0.2));
            s.write(&tag.at(x + 54.0 * u, y).enter("fade", "all", 0.25, 0.3).leave("fade", 0.2));
            s.write(&place.at(x + w1 + 24.0 * u, y).enter("mask_up", "all", 0.45, 0.4).leave("fade", 0.2));
        },
    ),
    t(
        "hud-target",
        "Target display",
        "Technical",
        "hud scan science fiction tracking corner",
        5.0,
        &[("label", "Label", "Target found"), ("detail", "Detail", "Range 0.42 km\nSignal 98 %"), ("color", "Colour", "#5ef2d6")],
        |s| {
            let (u, c, len) = (s.u, s.color("color"), s.len);
            let r = 210.0 * u;
            let arm = 60.0 * u;
            let path = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y): (f64, f64)| format!("M{:.1},{:.1} L{:.1},{:.1} L{:.1},{:.1}", x * r, y * (r - arm), x * r, y * r, x * (r - arm), y * r))
                .join(" ");
            let inn = s.t(0.6).clamp(1, (len / 2).max(1));
            let mut m = fade_out(s, map! {}, len, 0.3);
            m.insert("scale".into(), keys(&[(0, [170.0, 170.0], GLIDE), (inn, [100.0, 100.0], Ease::Linear)]));
            s.add("Corners", "path", map! { color: "#00000000", path: path, stroke: 5.0 * u, stroke_color: c.as_str() }, m, 0, len);
            let mut m = fade_out(s, map! {}, len, 0.3);
            m.insert("rotation".into(), expr(0.0, "value + time * 40"));
            let mut p = map! { color: "#00000000", size: [r * 1.36, r * 1.36], stroke: 3.0 * u, stroke_color: alpha(&c, 0.8) };
            p.insert("trim".into(), s.run(0.0, 0.72, 0.1, 0.9, GLIDE));
            s.add("Ring", "ellipse", p, m, 0, len);
            s.shape("Dot", "ellipse", map! { color: c.as_str(), size: [12.0 * u, 12.0 * u] }, [0.0, 0.0], [12.0 * u, 12.0 * u], Grow::Pop, 0.2, 0.3, 0.0);
            let label = text(s.text("label"), MONO, 32.0).weight(600.0).left().upper().spaced(80.0).color(&c);
            let detail = text(s.text("detail"), MONO, 24.0).weight(400.0).left().color(alpha(&c, 0.85)).lead(1.5);
            // Beside the target when there is room, below it otherwise.
            let beside = s.w / 2.0 - r - 90.0 * u;
            let (x, y, max) = if beside > 330.0 * u { (r + 50.0 * u, -r + 20.0 * u, beside) } else { (-r, r + 60.0 * u, r * 2.0 + 120.0 * u) };
            let (label, detail) = (label.within(max, 2), detail.within(max, 6));
            let (a, b) = (label.fit(u), detail.fit(u));
            s.write(&label.at(x, y + a.h / 2.0).enter("decode", "char", 0.7, 0.4).leave("flicker", 0.3));
            s.write(&detail.at(x, y + a.h + 34.0 * u + b.h / 2.0).enter("typewriter", "char", 1.0, 0.8).leave("flicker", 0.3));
        },
    ),
    t(
        "terminal",
        "Terminal",
        "Technical",
        "code command developer window typing",
        6.0,
        &[("text", "Lines", "$ build --release\nCompiling 214 units\nFinished in 9.2 s"), ("label", "Window title", "zsh"), ("color", "Colour", "#8affc1")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let w = s.safe_w().min(1150.0 * u);
            let body = text(s.text("text"), MONO, 38.0).weight(400.0).left().plain().color(&c).lead(1.55).within(w - 90.0 * u, 10);
            let f = body.fit(u);
            let h = (f.h + 160.0 * u).max(w * 0.42).min(s.h * 0.8);
            // The dark screen fills the whole window, so it meets the title bar at any size.
            s.shape(
                "Screen",
                "rectangle",
                map! { color: "#0e1014", size: [w - 2.0 * u, h - 2.0 * u], radius: 18.0 * u },
                [0.0, 0.0],
                [w, h],
                Grow::Pop,
                0.0,
                0.45,
                0.0,
            );
            s.shape(
                "Window",
                "frame",
                map! { style: "window", size: [w, h], color: "#2b2f38", label: s.text("label"), radius: 18.0 * u },
                [0.0, 0.0],
                [w, h],
                Grow::Pop,
                0.0,
                0.45,
                0.0,
            );
            let bar = (h * 0.054).clamp(18.0, 64.0);
            let time = (body.text.chars().count() as f64 * 0.045).clamp(0.6, 7.0);
            s.write(
                &body.at(-w / 2.0 + 46.0 * u, -h / 2.0 + bar + 48.0 * u + f.h / 2.0).enter("typewriter", "char", time, 0.4).overlap(0.0).leave("fade", 0.2),
            );
        },
    ),
    t(
        "data-panel",
        "Data panel",
        "Technical",
        "hud meters values status readout",
        5.0,
        &[("title", "Title", "System check"), ("text", "Lines, name: percent", "Fuel: 82\nHull: 97\nShield: 54"), ("color", "Colour", "#59c8ff")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let whole = s.text("text");
            let rows = lines(&whole, 5);
            let w = (560.0 * u).min(s.safe_w());
            let (row, top) = (92.0 * u, 118.0 * u);
            let h = top + rows.len() as f64 * row + 16.0 * u;
            let x = if s.w > 1500.0 * u { s.w / 2.0 - w - s.w * 0.06 } else { -w / 2.0 };
            let mid = x + w / 2.0;
            let p = map! { color: "#07121bd0", size: [w, h], radius: 6.0 * u, stroke: 2.0 * u, stroke_color: alpha(&c, 0.5) };
            s.shape("Panel", "rectangle", p, [mid, 0.0], [w, h], Grow::Top, 0.0, 0.6, 0.0);
            let y = -h / 2.0;
            s.write(
                &text(s.text("title"), MONO, 30.0)
                    .weight(600.0)
                    .left()
                    .upper()
                    .spaced(100.0)
                    .plain()
                    .color(&c)
                    .at(x + 36.0 * u, y + 56.0 * u)
                    .within(w - 72.0 * u, 1)
                    .enter("decode", "char", 0.6, 0.35)
                    .leave("fade", 0.2),
            );
            for (i, r) in rows.iter().enumerate() {
                let (name, value) = r.split_once(':').unwrap_or((r, "100"));
                let v = number(value, 100.0).clamp(0.0, 100.0);
                let (cy, wait) = (y + top + i as f64 * row, 0.5 + 0.12 * i as f64);
                s.write(
                    &text(name.trim(), MONO, 26.0)
                        .weight(400.0)
                        .left()
                        .plain()
                        .color("#dfeefa")
                        .at(x + 36.0 * u, cy + 6.0 * u)
                        .within(w * 0.6, 1)
                        .enter("fade", "all", 0.3, wait)
                        .leave("fade", 0.2),
                );
                let mut p = map! { style: "bar", color: c.as_str(), track: "#ffffff22", size: [w - 72.0 * u, 10.0 * u] };
                p.insert("progress".into(), s.run(0.0, v / 100.0, 0.0, 1.0, GLIDE));
                let (a, b) = (s.t(wait), s.len);
                let m = fade_out(s, map! { position: [mid, cy + 40.0 * u] }, b - a, 0.2);
                s.add("Meter", "progress", p, m, a, b);
            }
        },
    ),
    t(
        "callout-line",
        "Line callout",
        "Callouts",
        "label point arrow explain product part",
        5.0,
        &[
            ("label", "Label", "Carbon frame"),
            ("detail", "Detail", "1.2 kg"),
            ("x", "Point across, %", "42"),
            ("y", "Point down, %", "52"),
            ("color", "Colour", "#ffffff"),
        ],
        |s| {
            let (u, c, len) = (s.u, s.color("color"), s.len);
            let p = point(s, 42.0, 52.0);
            // The label goes to the side with more room.
            let side = if p[0] > 0.0 { -1.0 } else { 1.0 };
            let up = if p[1] < -s.h * 0.2 { 1.0 } else { -1.0 };
            let knee = [p[0] + side * 90.0 * u, p[1] + up * 120.0 * u];
            let room = (s.w / 2.0 - side * knee[0] - s.w * 0.05).max(120.0 * u);
            let at_side = |t: Text| if side > 0.0 { t.left() } else { t.right() };
            let label = at_side(text(s.text("label"), SANS, 44.0).weight(700.0)).within(room, 1);
            let detail = at_side(text(s.text("detail"), SANS, 30.0).weight(400.0)).color("#ffffffd0").within(room, 1);
            let (a, b) = (label.fit(u), detail.fit(u));
            let end = knee[0] + side * (a.w.max(b.w) + 20.0 * u).min(room);
            s.shape("Point", "ellipse", map! { color: c.as_str(), size: [20.0 * u, 20.0 * u] }, p, [20.0 * u, 20.0 * u], Grow::Pop, 0.0, 0.35, 0.0);
            s.shape(
                "Ring",
                "ellipse",
                map! { color: "#00000000", size: [48.0 * u, 48.0 * u], stroke: 3.0 * u, stroke_color: alpha(&c, 0.7) },
                p,
                [48.0 * u, 48.0 * u],
                Grow::Pop,
                0.08,
                0.4,
                0.0,
            );
            let path = format!("M{:.1},{:.1} L{:.1},{:.1} L{:.1},{:.1}", p[0] + side * 16.0 * u, p[1] + up * 21.0 * u, knee[0], knee[1], end, knee[1]);
            let mut l = map! { color: "#00000000", path: path, stroke: 3.5 * u, stroke_color: c.as_str() };
            l.insert("trim".into(), s.run(0.0, 1.0, 0.0, 0.6, SMOOTH));
            let from = s.t(0.2);
            let m = fade_out(s, map! {}, len - from, 0.25);
            s.add("Line", "path", l, m, from, len);
            s.write(&label.at(knee[0] + side * 12.0 * u, knee[1] - 18.0 * u - a.h / 2.0).enter("mask_up", "all", 0.5, 0.55).leave("fade", 0.25));
            s.write(&detail.at(knee[0] + side * 12.0 * u, knee[1] + 18.0 * u + b.h / 2.0).enter("mask_down", "all", 0.5, 0.65).leave("fade", 0.25));
        },
    ),
    t(
        "callout-circle",
        "Hand-drawn circle",
        "Callouts",
        "highlight look here mark scribble arrow",
        4.0,
        &[("label", "Label", "Look here!"), ("x", "Point across, %", "58"), ("y", "Point down, %", "45"), ("color", "Colour", "#ff4b3e")],
        |s| {
            let (u, c, len) = (s.u, s.color("color"), s.len);
            let p = point(s, 58.0, 45.0);
            let (rx, ry) = (170.0, 120.0);
            // Goes round a little more than once, like a pen would.
            let ring: Vec<String> = (0..=46)
                .map(|i| {
                    let a = -2.2 + i as f64 / 40.0 * std::f64::consts::TAU;
                    let k = 1.0 + 0.05 * (i as f64 * 0.35).sin() + 0.0022 * i as f64;
                    format!("{}{:.1},{:.1}", if i == 0 { "M" } else { "L" }, a.cos() * rx * k * u, a.sin() * ry * k * u)
                })
                .collect();
            let mut path = map! { color: "#00000000", path: ring.join(" "), stroke: 9.0 * u, stroke_color: c.as_str() };
            path.insert("trim".into(), s.run(0.0, 1.0, 0.0, 0.7, SMOOTH));
            let m = fade_out(s, map! { position: p }, len, 0.3);
            s.add("Circle", "path", path, m, 0, len);
            let up = if p[1] < -s.h * 0.15 { 1.0 } else { -1.0 };
            let label = text(s.text("label"), HAND, 88.0).weight(700.0).color(&c).within(s.safe_w() * 0.7, 2).lead(0.9);
            let f = label.fit(u);
            let edge = s.w * 0.46 - f.w / 2.0;
            s.write(
                &label
                    .at(p[0].clamp(-edge.max(0.0), edge.max(0.0)), p[1] + up * (ry * u + 60.0 * u + f.h / 2.0))
                    .enter("pop", "word", 0.5, 0.6)
                    .leave("fade", 0.3),
            );
        },
    ),
    t(
        "callout-box",
        "Box callout",
        "Callouts",
        "label arrow note tip tutorial",
        4.5,
        &[("label", "Label", "Press and hold"), ("x", "Point across, %", "50"), ("y", "Point down, %", "60"), ("color", "Colour", "#ffd60a")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let p = point(s, 50.0, 60.0);
            let label = text(s.text("label"), SANS, 46.0).weight(700.0).plain().color(ink_on(&c)).lead(1.2).within(s.safe_w() * 0.7, 2);
            let f = label.fit(u);
            let (w, h, tip) = (f.w + 64.0 * u, f.h + 52.0 * u, 34.0 * u);
            let up = if p[1] < -s.h * 0.2 { 1.0 } else { -1.0 };
            let y = p[1] + up * (tip + h / 2.0);
            let edge = (s.w * 0.48 - w / 2.0).max(0.0);
            let x = p[0].clamp(-edge, edge);
            // The tip points at the exact place even when the box has to stay inside the frame.
            let near = p[0] - x;
            let side = (w / 2.0 - tip - 16.0 * u).max(0.0);
            let near = near.clamp(-side, side);
            let e = -up * h / 2.0;
            let path =
                format!("M{:.1},{:.1} L{:.1},{:.1} L{:.1},{:.1} Z", near - tip * 0.8, e + up * 2.0, p[0] - x, e - up * tip, near + tip * 0.8, e + up * 2.0);
            let size = [w, h];
            s.shape("Tip", "path", map! { color: c.as_str(), path: path }, [x, y], size, Grow::Pop, 0.0, 0.4, 0.0);
            s.block("Box", [x, y], size, 14.0 * u, &c, Grow::Pop, 0.0, 0.4);
            s.write(&label.at(x, y).enter("fade", "all", 0.3, 0.2).leave("fade", 0.2));
        },
    ),
    t(
        "stat-number",
        "Big number",
        "Numbers",
        "statistic count percent growth data",
        4.5,
        &[
            ("value", "Number", "87"),
            ("prefix", "Before", ""),
            ("suffix", "After", "%"),
            ("label", "Label", "of viewers watch without sound"),
            ("color", "Colour", "#7cf5a5"),
        ],
        |s| {
            let (u, c, len) = (s.u, s.color("color"), s.len);
            let raw = s.text("value");
            let (v, d) = (number(&raw, 87.0), decimals(&raw));
            let label = text(s.text("label"), SANS, 48.0).weight(500.0).lead(1.25).within(s.safe_w().min(1000.0 * u), 3);
            let f = label.fit(u);
            let shown = format!("{}{raw}{}", s.text("prefix"), s.text("suffix"));
            let big = text(shown, SPACE, 330.0).weight(700.0).spaced(-30.0).within(s.safe_w(), 1).fit(u);
            let mut p = map! {
                font: SPACE, weight: 700.0, tracking: -30.0, size: big.size, from: 0.0, to: v, decimals: d, prefix: s.text("prefix"),
                suffix: s.text("suffix"), color: c.as_str(), shadow_color: "#00000060", shadow_blur: 26.0 * u, anim_in: "rise", anim_by: "all",
                anim_in_time: s.t(0.5).max(1) as f64, anim_out: "fade", anim_out_time: s.t(0.4).max(1) as f64,
            };
            p.insert("progress".into(), s.run(0.0, 1.0, 0.0, 1.6, GLIDE));
            let h = big.h + 70.0 * u + f.h;
            s.add("Number", "counter", p, map! { position: [0.0, -h / 2.0 + big.h / 2.0] }, 0, len);
            s.write(&label.at(0.0, h / 2.0 - f.h / 2.0).enter("rise", "word", 0.8, 0.5).overlap(80.0).leave("fade", 0.4));
        },
    ),
    t(
        "stat-row",
        "Three numbers",
        "Numbers",
        "statistics results data report kpi",
        5.0,
        &[("text", "Lines, number: label", "42: countries\n1200: volunteers\n98%: recycled"), ("color", "Colour", "#ffd166")],
        |s| {
            let (u, c, len) = (s.u, s.color("color"), s.len);
            let whole = s.text("text");
            let rows = lines(&whole, 4);
            let n = rows.len().max(1) as f64;
            let down = s.w < s.h * 1.15;
            let (cell_w, cell_h) = if down { (s.safe_w(), (s.h * 0.7 / n).min(330.0 * u)) } else { (s.safe_w() / n, 300.0 * u) };
            for (i, r) in rows.iter().enumerate() {
                let (value, label) = r.split_once(':').unwrap_or((r, ""));
                let digits: String = value.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect();
                let (before, after) = value.trim().split_once(&digits).unwrap_or(("", ""));
                let at = i as f64 - (n - 1.0) / 2.0;
                let (x, y) = if down { (0.0, at * cell_h) } else { (at * cell_w, 0.0) };
                let big = text(format!("{} ", value.trim()), SPACE, 140.0).weight(700.0).within(cell_w * 0.86, 1).fit(u);
                let mut p = map! {
                    font: SPACE, weight: 700.0, size: big.size, from: 0.0, to: number(&digits, 0.0), decimals: decimals(&digits), prefix: before,
                    suffix: after, color: c.as_str(), shadow_color: "#00000070", shadow_blur: 24.0 * u, anim_in: "rise", anim_by: "all",
                    anim_in_time: s.t(0.5).max(1) as f64, anim_out: "fade", anim_out_time: s.t(0.4).max(1) as f64,
                };
                p.insert("progress".into(), s.run(0.0, 1.0, 0.0, 1.4, GLIDE));
                let wait = 0.18 * i as f64;
                let from = s.t(wait);
                s.add("Number", "counter", p, map! { position: [x, y - 34.0 * u] }, from, len);
                s.write(
                    &text(label.trim(), SANS, 36.0)
                        .weight(500.0)
                        .at(x, y + 74.0 * u)
                        .within(cell_w * 0.86, 2)
                        .enter("fade", "all", 0.6, wait + 0.35)
                        .leave("fade", 0.4),
                );
            }
        },
    ),
    t(
        "stat-ring",
        "Percent ring",
        "Numbers",
        "progress circle statistic data",
        4.5,
        &[("value", "Percent", "72"), ("label", "Label", "of the reef has recovered"), ("color", "Colour", "#40c9ff")],
        |s| {
            let (u, c, len) = (s.u, s.color("color"), s.len);
            let v = number(&s.text("value"), 72.0).clamp(0.0, 100.0);
            let d = 460.0 * u;
            let label = text(s.text("label"), SANS, 44.0).weight(500.0).lead(1.25).within(s.safe_w().min(900.0 * u), 3);
            let f = label.fit(u);
            let y = -f.h / 2.0 - 36.0 * u;
            let mut p = map! { style: "ring", color: c.as_str(), track: "#ffffff2a", size: [d, d] };
            p.insert("progress".into(), s.run(0.0, v / 100.0, 0.1, 1.6, GLIDE));
            let mut m = fade_out(s, map! { position: [0.0, y] }, len, 0.4);
            m.insert("scale".into(), keys(&[(0, [80.0, 80.0], GLIDE), (s.t(0.6).max(1), [100.0, 100.0], Ease::Linear)]));
            s.add("Ring", "progress", p, m, 0, len);
            let mut p = map! {
                font: SANS, weight: 700.0, size: 130.0 * u, from: 0.0, to: v, suffix: "%", shadow_color: "#00000060", shadow_blur: 20.0 * u,
                anim_in: "fade", anim_by: "all", anim_out: "fade", anim_in_time: s.t(0.4).max(1) as f64, anim_out_time: s.t(0.4).max(1) as f64,
            };
            p.insert("progress".into(), s.run(0.0, 1.0, 0.1, 1.6, GLIDE));
            s.add("Number", "counter", p, map! { position: [0.0, y] }, 0, len);
            s.write(&label.at(0.0, y + d / 2.0 + 62.0 * u + f.h / 2.0).enter("rise", "word", 0.8, 0.5).overlap(80.0).leave("fade", 0.4));
        },
    ),
    t(
        "chart-bars",
        "Bar chart",
        "Numbers",
        "graph data growth report bars",
        6.0,
        &[
            ("title", "Title", "Visitors by season"),
            ("values", "Values", "18, 34, 62, 41"),
            ("labels", "Labels", "Winter, Spring, Summer, Autumn"),
            ("color", "Colour", "#6ea8ff"),
            ("color2", "Second colour", "#b08cff"),
        ],
        |s| {
            let (u, len) = (s.u, s.len);
            let (w, h) = (s.safe_w().min(1200.0 * u), (s.h * 0.5).min(620.0 * u));
            let title = text(s.text("title"), SANS, 60.0).weight(700.0).within(w, 2);
            let f = title.fit(u);
            let y = f.h / 2.0 + 30.0 * u;
            let mut p = map! {
                style: "bars", values: clean_values(&s.text("values")), labels: s.text("labels"), color: s.color("color"), color2: s.color("color2"),
                text_color: "#ffffff", size: [w, h],
            };
            p.insert("progress".into(), s.run(0.0, 1.0, 0.3, 1.6, GLIDE));
            let m = fade_out(s, map! { position: [0.0, y] }, len, 0.4);
            s.add("Chart", "chart", p, m, 0, len);
            s.write(&title.at(0.0, y - h / 2.0 - 54.0 * u - f.h / 2.0).enter("mask_up", "line", 0.7, 0.0).leave("fade", 0.4));
        },
    ),
    t(
        "chart",
        "Chart from a table",
        "Numbers",
        "graph data table line bars ring pie infographic statistics figures report",
        8.0,
        &[
            ("title", "Heading", "More visitors than ever"),
            ("subtitle", "What is counted", "Visitors a year"),
            ("data", "Rows, name | number", chart::SAMPLE),
            ("form", "Form: bars, line or ring", "line"),
            ("unit", "Unit, such as $ or %", ""),
            ("highlight", "Name that stands out", "2020"),
            ("source", "Source", "Source: example figures"),
            ("color", "Colour", chart::COLOR),
            ("back", "Behind it: dark, light, panel or none", "dark"),
            ("font", "Typeface", SANS),
        ],
        chart::draw,
    ),
    t(
        "price-card",
        "Price card",
        "Numbers",
        "shop product offer sale cost buy",
        4.5,
        &[("name", "Product", "Ceramic pour-over"), ("price", "Price", "$38"), ("before", "Old price", "$52"), ("color", "Colour", "#1f7a5c")],
        |s| {
            let (u, y, c) = (s.u, s.low(), s.color("color"));
            let name = text(s.text("name"), SANS, 36.0).weight(500.0).left().plain().color("#4a4e57").within(s.safe_w() * 0.7, 1);
            let price = text(s.text("price"), SPACE, 100.0).weight(700.0).left().plain().color(&c).within(s.safe_w() * 0.5, 1);
            let old = text(s.text("before"), SPACE, 44.0).weight(500.0).left().plain().color("#8d919b").within(s.safe_w() * 0.25, 1);
            let (a, b, o) = (name.fit(u), price.fit(u), old.fit(u));
            let has_old = !s.text("before").trim().is_empty();
            let inner = a.w.max(b.w + if has_old { o.w + 30.0 * u } else { 0.0 });
            let (w, h) = (inner + 92.0 * u, a.h + b.h + 124.0 * u);
            let (x, top) = (-inner / 2.0, y - h / 2.0);
            s.block("Card", [0.0, y], [w, h], 22.0 * u, "#ffffff", Grow::Pop, 0.0, 0.45);
            s.write(&name.at(x, top + 44.0 * u + a.h / 2.0).enter("fade", "all", 0.4, 0.25).leave("fade", 0.2));
            let py = top + h - 46.0 * u - b.h / 2.0;
            if has_old {
                let ox = x + b.w + 30.0 * u;
                s.write(&old.at(ox, py + b.h / 2.0 - o.h / 2.0).enter("fade", "all", 0.3, 0.35).leave("fade", 0.2));
                s.block("Strike", [ox + o.w / 2.0, py + b.h / 2.0 - o.h / 2.0], [o.w + 14.0 * u, 5.0 * u], 2.0 * u, "#e5484d", Grow::Left, 0.8, 0.35);
            }
            s.write(&price.at(x, py).enter("pop", "all", 0.45, if has_old { 1.05 } else { 0.4 }).leave("fade", 0.2));
        },
    ),
    t(
        "split-headline",
        "Split headline",
        "Headlines",
        "two sides versus compare divided",
        4.0,
        &[("left", "Left", "Before"), ("right", "Right", "After"), ("color", "Colour", "#ffffff")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let tall = s.h > s.w;
            let half = if tall { s.safe_w() } else { s.w * 0.4 };
            let side = |id: &str, size: f64| text(s.text(id), SYNE, size).weight(700.0).within(half, 2).lead(1.0);
            let size = side("left", 130.0).fit(u).size.min(side("right", 130.0).fit(u).size) / u;
            let (a, b) = (side("left", size), side("right", size));
            if tall {
                s.block("Line", [0.0, 0.0], [s.w * 0.84, 4.0 * u], 0.0, &c, Grow::Wide, 0.0, 0.8);
                s.write(&a.at(0.0, -s.h * 0.25).enter("slide_right", "all", 0.8, 0.25).leave("fade", 0.4));
                s.write(&b.at(0.0, s.h * 0.25).enter("slide_left", "all", 0.8, 0.35).leave("fade", 0.4));
            } else {
                s.block("Line", [0.0, 0.0], [4.0 * u, s.h * 0.7], 0.0, &c, Grow::Top, 0.0, 0.8);
                s.write(&a.at(-s.w * 0.25, 0.0).enter("slide_right", "all", 0.8, 0.25).leave("fade", 0.4));
                s.write(&b.at(s.w * 0.25, 0.0).enter("slide_left", "all", 0.8, 0.35).leave("fade", 0.4));
            }
        },
    ),
    t(
        "headline-bar",
        "Marker headline",
        "Headlines",
        "highlight newspaper article important",
        4.5,
        &[("text", "Headline", "The city that turned its rooftops green"), ("color", "Marker", "#ffe45c")],
        |s| {
            let c = s.color("color");
            let u = s.u;
            // Every line gets its own marker stroke behind it.
            let t = text(s.text("text"), PLAYFAIR, 96.0).weight(700.0).plain().color(ink_on(&c)).lead(1.42).within(s.safe_w().min(1300.0 * u), 5);
            let f = t.fit(u);
            let rows = split_lines(&t, &f);
            let step = f.size * 1.42;
            for (i, r) in rows.iter().enumerate() {
                let y = (i as f64 - (rows.len() - 1) as f64 / 2.0) * step;
                let line = Text { text: r.clone(), size: f.size / u, lines: 1, ..t.clone() };
                let w = line.fit(u).w + 44.0 * u;
                let wait = 0.14 * i as f64;
                s.block("Marker", [0.0, y], [w, step * 0.92], 4.0 * u, &c, Grow::Left, wait, 0.6);
                s.write(&line.at(0.0, y).enter("fade", "all", 0.3, wait + 0.25).leave("fade", 0.2));
            }
        },
    ),
    t(
        "headline-corner",
        "Corner headline",
        "Headlines",
        "magazine editorial large left",
        5.0,
        &[("small", "Small line", "Field notes"), ("title", "Headline", "What the river remembers"), ("color", "Colour", "#ffffff")],
        |s| {
            let (u, x, c) = (s.u, s.left(), s.color("color"));
            let a = text(s.text("small"), SANS, 30.0).weight(600.0).left().upper().spaced(180.0).color(&c).within(s.safe_w(), 1);
            let t = text(s.text("title"), SERIF, 170.0).weight(400.0).left().lead(0.96).color(&c).within((s.w * 0.66).max(900.0 * u).min(s.safe_w()), 4);
            let (fa, f) = (a.fit(u), t.fit(u));
            let bottom = if s.tall() { s.h * 0.27 } else { s.h * 0.4 };
            s.write(&t.at(x, bottom - f.h / 2.0).enter("mask_up", "line", 1.0, 0.15).overlap(60.0).leave("fade", 0.5));
            s.write(&a.at(x, bottom - f.h - 60.0 * u - fa.h / 2.0).enter("fade", "all", 0.7, 0.0).leave("fade", 0.4));
        },
    ),
    t(
        "list",
        "List",
        "Headlines",
        "points ingredients agenda bullets items",
        7.0,
        &[("title", "Title", "You will need"), ("text", "Lines", "Two ripe lemons\nA pinch of salt\nCold butter"), ("color", "Colour", "#ffb238")],
        |s| {
            let (u, c) = (s.u, s.color("color"));
            let whole = s.text("text");
            let rows = lines(&whole, 8);
            let max = s.safe_w().min(1100.0 * u);
            let head = text(s.text("title"), SANS, 78.0).weight(700.0).left().within(max, 2).lead(1.1);
            let f = head.fit(u);
            let items: Vec<(Text, Fit)> = rows
                .iter()
                .map(|r| {
                    let t = text(r.as_str(), SANS, 50.0).weight(500.0).left().within(max - 56.0 * u, 2);
                    let f = t.fit(u);
                    (t, f)
                })
                .collect();
            let gap = 44.0 * u;
            let total = f.h + 70.0 * u + items.iter().map(|i| i.1.h + gap).sum::<f64>() - gap;
            let wide = items.iter().map(|i| i.1.w + 56.0 * u).fold(f.w, f64::max);
            let (x, mut y) = (-wide / 2.0, -total / 2.0);
            s.write(&head.at(x, y + f.h / 2.0).enter("mask_up", "line", 0.7, 0.0).leave("fade", 0.4));
            y += f.h + 70.0 * u;
            let n = items.len() as f64;
            for (i, (t, f)) in items.into_iter().enumerate() {
                let wait = 0.4 + i as f64 * (2.6 / n).min(0.5);
                let cy = y + f.h / 2.0;
                s.shape(
                    "Dot",
                    "ellipse",
                    map! { color: c.as_str(), size: [16.0 * u, 16.0 * u] },
                    [x + 10.0 * u, cy],
                    [16.0 * u, 16.0 * u],
                    Grow::Pop,
                    wait,
                    0.3,
                    0.0,
                );
                s.write(&t.at(x + 56.0 * u, cy).enter("slide_left", "all", 0.6, wait).leave("fade", 0.4));
                y += f.h + gap;
            }
        },
    ),
    t(
        "now-playing",
        "Now playing",
        "Social",
        "music song artist album podcast audio waveform",
        6.0,
        &[("title", "Song", "Paper boats"), ("artist", "Artist", "The Late Trains"), ("color", "Colour", "#ff7a45")],
        |s| {
            let (u, y, c, len) = (s.u, s.low(), s.color("color"), s.len);
            let max = s.safe_w() - 230.0 * u;
            let t = text(s.text("title"), SANS, 42.0).weight(700.0).left().plain().within(max.min(560.0 * u), 1);
            let a = text(s.text("artist"), SANS, 28.0).weight(400.0).left().plain().color("#ffffffb8").within(max.min(560.0 * u), 1);
            let (f, g) = (t.fit(u), a.fit(u));
            let (h, w) = (168.0 * u, f.w.max(g.w).max(300.0 * u) + 206.0 * u);
            let x = -w / 2.0;
            s.block("Card", [0.0, y], [w, h], 24.0 * u, "#111217e6", Grow::Pop, 0.0, 0.45);
            let d = 112.0 * u;
            let cover = [x + 28.0 * u + d / 2.0, y];
            s.block("Cover", cover, [d, d], 14.0 * u, &c, Grow::Pop, 0.15, 0.4);
            s.shape(
                "Record",
                "ellipse",
                map! { color: "#111217", size: [d * 0.62, d * 0.62], stroke: 5.0 * u, stroke_color: "#ffffff30" },
                cover,
                [d, d],
                Grow::Pop,
                0.25,
                0.4,
                0.0,
            );
            let left = x + 28.0 * u + d + 28.0 * u;
            s.write(&t.at(left, y - 44.0 * u).enter("mask_up", "all", 0.5, 0.3).leave("fade", 0.2));
            s.write(&a.at(left, y - 4.0 * u).enter("mask_up", "all", 0.5, 0.4).leave("fade", 0.2));
            let size = [w - d - 92.0 * u, 34.0 * u];
            let from = s.t(0.45);
            let m = fade_out(s, map! { position: [left + size[0] / 2.0, y + 46.0 * u] }, len - from, 0.2);
            s.add("Sound", "waveform", map! { style: "mirror", color: c.as_str(), color2: "#ffffff", size: size, bands: 40.0 }, m, from, len);
        },
    ),
];

/// A title with a smaller line below, centred together.
fn pair(s: &mut Stage, title: Text, sub: Text, gap: f64) {
    let u = s.u;
    let title = if title.max == f64::MAX { title.within(s.safe_w(), 3) } else { title };
    let sub = if sub.max == f64::MAX { sub.within(s.safe_w(), 2) } else { sub };
    let a = title.fit(u);
    let b = if sub.text.trim().is_empty() { Fit { size: 1.0, w: 0.0, h: -gap * u, lines: 0, wrap: 0.0 } } else { sub.fit(u) };
    let h = a.h + gap * u + b.h;
    s.write(&title.at(0.0, -h / 2.0 + a.h / 2.0));
    s.write(&sub.at(0.0, h / 2.0 - b.h / 2.0));
}

/// One word after the other over the whole frame, on a colour that swaps.
fn kinetic(s: &mut Stage, font: &'static str, weight: f64, anim: &'static str) {
    let (c, c2) = (s.color("color"), s.color("color2"));
    let whole = s.text("text");
    let mut list: Vec<String> = whole.split_whitespace().map(String::from).collect();
    // Never faster than about seven words a second: neighbours join instead.
    let most = ((s.len as f64 / s.fps * 7.0) as usize).clamp(1, 40).min(s.len as usize);
    while list.len() > most {
        let i = (0..list.len() - 1).min_by_key(|i| list[*i].len() + list[i + 1].len()).unwrap_or(0);
        let next = list.remove(i + 1);
        list[i] = format!("{} {next}", list[i]);
    }
    // Long words stay longer.
    let share: Vec<f64> = list.iter().map(|w| 4.0 + w.chars().count() as f64).collect();
    let total: f64 = share.iter().sum::<f64>().max(1.0);
    let (mut at, mut a) = (0.0, 0i64);
    let solid = anim == "stomp";
    for (i, w) in list.iter().enumerate() {
        at += share[i];
        let b = if i + 1 == list.len() { s.len } else { ((at / total * s.len as f64).round() as i64).max(a + 1) };
        if a >= s.len {
            break;
        }
        let (paper, ink) = if i % 2 == 0 { (&c, ink_on(&c)) } else { (&c2, ink_on(&c2)) };
        if solid {
            s.add_on(0, "Colour", "solid", map! { color: paper.as_str() }, map! {}, a, b);
        }
        let color = if solid { ink.to_string() } else { paper.clone() };
        let t =
            text(w.as_str(), font, 420.0).weight(weight).upper().color(color).lead(1.02).within(s.w * 0.88, 2).enter(anim, "all", 0.18, 0.0).leave("none", 0.1);
        let t = if solid { t.plain() } else { t };
        s.write_span(Some(solid as usize), &t, a, b);
        a = b;
    }
}

/// Adds an opacity that goes to nothing at the end.
fn fade_out(s: &Stage, mut m: vv_core::ParamMap, frames: i64, time: f64) -> vv_core::ParamMap {
    let end = (frames - 1).max(1);
    let t = s.t(time).clamp(1, (frames / 3).max(1));
    m.insert("opacity".into(), keys(&[((end - t).max(0), 100.0, Ease::EaseIn), (end, 0.0, Ease::Linear)]));
    m
}

/// The point a callout shows, from per cent fields.
fn point(s: &Stage, x: f64, y: f64) -> [f64; 2] {
    let v = |k: &str, d: f64| number(&s.text(k), d).clamp(2.0, 98.0) / 100.0 - 0.5;
    [v("x", x) * s.w, v("y", y) * s.h]
}

/// Keys on one frame keep the later value.
fn dedup(list: Vec<(i64, f64, Ease)>) -> Vec<(i64, f64, Ease)> {
    let mut out: Vec<(i64, f64, Ease)> = vec![];
    for k in list {
        if out.last().is_some_and(|l| l.0 == k.0) {
            out.pop();
        }
        out.push(k);
    }
    out
}

/// The first number in a text.
fn number(s: &str, default: f64) -> f64 {
    let clean: String =
        s.chars().filter(|c| *c != ',').skip_while(|c| !c.is_ascii_digit() && *c != '-').take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect();
    clean.trim_end_matches(['.', '-']).parse().ok().filter(|v: &f64| v.is_finite() && v.abs() < 1e12).unwrap_or(default)
}

fn decimals(s: &str) -> f64 {
    s.split_once('.').map_or(0, |(_, d)| d.chars().take_while(char::is_ascii_digit).count()).min(6) as f64
}

fn clean_values(s: &str) -> String {
    let v: Vec<String> = s.split([',', ';', '\n']).filter(|p| p.chars().any(|c| c.is_ascii_digit())).map(|p| number(p, 0.0).to_string()).take(24).collect();
    if v.is_empty() { "1, 2, 3".into() } else { v.join(", ") }
}

/// Lines of a field. One-line inputs can use a bar between them.
fn lines(s: &str, most: usize) -> Vec<String> {
    let list: Vec<String> = s.split(['\n', '|']).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).take(most).collect();
    if list.is_empty() { vec![" ".into()] } else { list }
}

/// The lines a text breaks into at its fitted size.
fn split_lines(t: &Text, f: &Fit) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for para in t.text.split('\n') {
        let mut line = String::new();
        for w in para.split_whitespace() {
            let next = if line.is_empty() { w.to_string() } else { format!("{line} {w}") };
            if !line.is_empty() && t.width(&next) * f.size > t.max {
                out.push(std::mem::replace(&mut line, w.to_string()));
            } else {
                line = next;
            }
        }
        out.push(line);
    }
    out.retain(|l| !l.is_empty());
    out
}

fn find(id: &str) -> Option<&'static Title> {
    let id = id.strip_prefix("title/")?;
    TITLES.iter().find(|t| t.id == id)
}

pub(crate) fn assets(out: &mut Vec<Asset>) {
    out.extend(TITLES.iter().map(|t| Asset {
        id: format!("title/{}", t.id),
        kind: Kind::Title,
        name: t.name.into(),
        category: t.category.into(),
        tags: words(t.tags),
        seconds: Some(t.seconds),
        hit: 0.0,
        credit: crate::ours(),
    }));
}

pub(crate) fn fields(id: &str) -> Option<&'static [Field]> {
    find(id).map(|t| t.fields)
}

/// The value of a field: the given one, or the default. A colour that cannot be read counts as not given.
pub(crate) fn value(fields: &[Field], values: &[(String, String)], key: &str) -> String {
    let default = fields.iter().find(|f| f.0 == key).map_or("", |f| f.2);
    let given = values.iter().rev().find(|v| v.0 == key).map(|v| v.1.as_str());
    match given {
        Some(v) if key.starts_with("color") => {
            if is_color(v) {
                v.trim().into()
            } else {
                default.into()
            }
        }
        Some(v) => v.replace("\r\n", "\n"),
        None => default.into(),
    }
}

pub(crate) fn title(id: &str, p: &Project, sequence: u64, duration: i64, values: &[(String, String)]) -> Option<Vec<Layer>> {
    let t = find(id)?;
    let set = &p.sequence(sequence)?.settings;
    Some(draw(t, set.width as f64, set.height as f64, set.rate.fps(), duration, values))
}

fn draw(t: &Title, w: f64, h: f64, fps: f64, duration: i64, values: &[(String, String)]) -> Vec<Layer> {
    let len = duration.max(1);
    let get = |key: &str| value(t.fields, values, key);
    // Below about two and a half seconds everything moves faster so that it still settles.
    let press = (len as f64 / fps / 2.5).min(1.0);
    let mut s = Stage { w, h, u: w.min(h) / 1080.0, fps, len, press, get: &get, out: vec![] };
    (t.draw)(&mut s);
    // An empty text leaves its track out, so the rest moves down.
    let mut used: Vec<usize> = s.out.iter().map(|l| l.track).collect();
    used.sort_unstable();
    used.dedup();
    for l in &mut s.out {
        l.track = used.iter().position(|t| *t == l.track).unwrap_or(0);
    }
    s.out
}
