use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

use super::out::{Color, Corners, Face, Fill, Fit, Item, Kind, Look, Mood, Move, Paint, Shape, Stop};
use super::shape::{get, path_data};
use super::text::{DOWN, UP};

pub struct Place<'a> {
    pub assets: &'a str,
    pub offset: &'a dyn Fn(u64) -> f32,
}

const RIM: &str = "inset 0 .5px .5px rgba(255,255,255,.34), inset 0 1.2px 1px rgba(255,255,255,.12), inset 0 5px 5px -3px rgba(255,255,255,.07), inset 0 -.5px .5px rgba(255,255,255,.32), inset 0 -1.2px 1px rgba(255,255,255,.10), inset 0 -5px 5px -3px rgba(255,255,255,.06), inset .5px 0 .5px rgba(255,255,255,.12), inset -.5px 0 .5px rgba(255,255,255,.12)";
const RIM_LIGHT: &str = "inset 0 .5px .5px #fff, inset 0 -.5px .5px #fff, 0 0 0 .5px rgba(0,0,0,.10), 0 4px 16px rgba(0,0,0,.09)";

fn mentions(text: &str, tint: Color) -> String {
    text.split_inclusive(char::is_whitespace)
        .map(|word| match word.strip_prefix('@') {
            Some(rest) => {
                let end = rest.find(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | '_' | '/' | '-')).unwrap_or(rest.len());
                format!("<span style=\"color:{}\">@{}</span>{}", tint.css(), esc(&rest[..end]), esc(&rest[end..]))
            }
            None => esc(word),
        })
        .collect()
}

fn esc(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

fn stops(list: &[Stop]) -> String {
    list.iter().map(|s| format!("{} {:.3}%", s.color.css(), s.at * 100.)).collect::<Vec<_>>().join(",")
}

fn corners(c: &Corners) -> String {
    format!("border-radius:{}px {}px {}px {}px;", c.tl, c.tr, c.br, c.bl)
}

fn look(l: &Look, out: &mut String) {
    let mut shades: Vec<String> = Vec::new();
    match &l.fill {
        Fill::None => {}
        Fill::Solid { color } => _ = write!(out, "background:{};", color.css()),
        Fill::Linear { angle, stops: s } => _ = write!(out, "background:linear-gradient({angle}deg,{});", stops(s)),
        Fill::Radial { x, y, rx, ry, stops: s } => {
            _ = write!(out, "background:radial-gradient({rx}px {ry}px at {x}px {y}px,{});", stops(s));
        }
        Fill::Glass { tint, blur, rim, light } => {
            _ = write!(out, "background:{};backdrop-filter:blur({blur}px) saturate(180%);", tint.css());
            if *rim {
                shades.push(if *light { RIM_LIGHT } else { RIM }.into());
            }
        }
    }
    out.push_str(&corners(&l.corners));
    if let Some(e) = &l.edge {
        let kind = if e.dashed { "dashed" } else { "solid" };
        _ = write!(out, "border-style:{kind};border-color:{};border-width:{}px {}px {}px {}px;", e.color.css(), e.top, e.right, e.bottom, e.left);
    }
    shades.extend(l.shadows.iter().map(|s| {
        format!("{}{}px {}px {}px {}px {}", if s.inset { "inset " } else { "" }, s.x, s.y, s.blur, s.spread, s.color.css())
    }));
    if !shades.is_empty() {
        _ = write!(out, "box-shadow:{};", shades.join(","));
    }
    if l.opacity != 1. {
        _ = write!(out, "opacity:{};", l.opacity);
    }
    if l.clip {
        out.push_str("overflow:hidden;");
    }
    if l.blur > 0. {
        _ = write!(out, "backdrop-filter:blur({}px);", l.blur);
    }
    if let Some(f) = &l.fade {
        _ = write!(out, "mask-image:linear-gradient({}deg,{});", f.angle, stops(&f.stops));
    }
    if l.turn != 0. || l.zoom_x != 1. || l.zoom_y != 1. {
        _ = write!(out, "transform:rotate({}deg) scale({},{});", l.turn, l.zoom_x, l.zoom_y);
    }
}

fn paint(p: Paint) -> String {
    match p {
        Paint::None => "none".into(),
        Paint::Current => "currentColor".into(),
        Paint::Fixed { color } => color.css(),
    }
}

fn shape(s: &Shape, color: Color, out: &mut String) {
    _ = write!(
        out,
        "<svg viewBox=\"{} {} {} {}\" style=\"position:absolute;inset:0;width:100%;height:100%;overflow:visible;color:{}\">",
        s.x,
        s.y,
        s.w,
        s.h,
        color.css()
    );
    for p in &s.strokes {
        let (cap, join) = if p.round { ("round", "round") } else { ("butt", "miter") };
        let dash = p.dash.iter().map(f32::to_string).collect::<Vec<_>>().join(" ");
        _ = write!(
            out,
            "<path d=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\" opacity=\"{}\" fill-rule=\"{}\" stroke-dasharray=\"{dash}\"></path>",
            path_data(&p.points),
            paint(p.fill),
            paint(p.line),
            p.width,
            p.opacity,
            if p.even_odd { "evenodd" } else { "nonzero" }
        );
    }
    out.push_str("</svg>");
}

pub fn eyes_svg(mood: Mood) -> &'static str {
    match mood {
        Mood::Work => {
            r#"<svg viewBox="0 0 80 32"><path fill="currentColor" d="M2 7Q1 3 7 5L33 11C36 24 4 23 2 7M78 7Q79 3 73 5L47 11C44 24 76 23 78 7M31 20Q40 28 49 20C49 32 31 32 31 20"/></svg>"#
        }
        Mood::Need => {
            r##"<svg viewBox="0 0 80 32"><circle cx="19" cy="14" r="13.5" fill="currentColor"/><circle cx="61" cy="14" r="13.5" fill="currentColor"/><circle cx="22" cy="12" r="4.5" fill="#1a1405"/><circle cx="58" cy="12" r="4.5" fill="#1a1405"/><ellipse cx="40" cy="26" rx="4" ry="3.5" fill="currentColor"/></svg>"##
        }
        Mood::Done => {
            r#"<svg viewBox="0 0 80 32"><path fill="none" stroke="currentColor" stroke-width="5.5" stroke-linecap="round" d="M6 15Q18 1 30 15M50 15Q62 1 74 15"/><path fill="currentColor" d="M31 19Q40 27 49 19C49 32 31 32 31 19"/></svg>"#
        }
        Mood::Fail => {
            r#"<svg viewBox="0 0 80 32"><path fill="currentColor" d="M3 13Q3 10 6 9L31 3C38 20 8 28 3 13M77 13Q77 10 74 9L49 3C42 20 72 28 77 13"/><path fill="none" stroke="currentColor" stroke-width="5.5" stroke-linecap="round" d="M33 27Q40 20 47 27"/></svg>"#
        }
        Mood::Idle => {
            r#"<svg viewBox="0 0 80 32"><path fill="none" stroke="currentColor" stroke-width="5.5" stroke-linecap="round" d="M6 11Q18 19 30 11M50 11Q62 19 74 11"/></svg>"#
        }
    }
}

fn file(src: &str, place: &Place) -> String {
    match src.strip_prefix("asset:") {
        Some(name) => {
            let found = ["png", "jpg", "webp"].iter().map(|e| format!("{}/{name}.{e}", place.assets)).find(|p| std::path::Path::new(p).exists());
            format!("file://{}", found.unwrap_or_else(|| format!("{}/{name}.png", place.assets)))
        }
        None if src.starts_with('/') => format!("file://{src}"),
        None => src.into(),
    }
}

fn one(item: &Item, kids: &HashMap<u64, Vec<Arc<Item>>>, place: &Place, out: &mut String) {
    let mut css = format!("position:absolute;box-sizing:border-box;left:{}px;top:{}px;width:{}px;height:{}px;", item.x, item.y, item.w, item.h);
    let edge = item.look.as_ref().and_then(|l| l.edge);
    if let Some(l) = &item.look {
        look(l, &mut css);
    }
    let mut inner = String::new();
    match &item.kind {
        Kind::Box => {}
        Kind::Text { runs, chips, inks, .. } => {
            for c in chips {
                _ = write!(
                    inner,
                    "<i style=\"position:absolute;left:{}px;top:{}px;width:{}px;height:{}px;border-radius:{}px;background:{}\"></i>",
                    c.x,
                    c.y,
                    c.w,
                    c.h,
                    c.radius,
                    c.color.css()
                );
            }
            for r in runs {
                let k = &inks[r.ink as usize];
                let (up, down) = ((k.size * UP).round(), (k.size * DOWN).round());
                let (family, weight) = match k.face {
                    Face::Regular => ("Geist", 400),
                    Face::Medium => ("Geist", 500),
                    Face::SemiBold => ("Geist", 600),
                    Face::Bold => ("Geist", 700),
                    Face::Mono => ("Geist Mono", 400),
                    Face::MonoMedium => ("Geist Mono", 500),
                };
                let line = match (k.under, k.strike) {
                    (true, _) => "text-decoration:underline;",
                    (_, true) => "text-decoration:line-through;",
                    _ => "",
                };
                _ = write!(
                    inner,
                    "<span style=\"position:absolute;white-space:pre;left:{}px;top:{}px;font:{} {weight} {}px/{}px '{family}',system-ui;letter-spacing:{}px;color:{};{line}{}\">{}</span>",
                    r.x,
                    r.y - up,
                    if k.italic { "italic" } else { "normal" },
                    k.size,
                    up + down,
                    k.track,
                    k.color.css(),
                    if k.tabular { "font-variant-numeric:tabular-nums;" } else { "" },
                    esc(&r.text)
                );
            }
        }
        Kind::Shape { shape: id, color, .. } => {
            if let Some(s) = get(*id) {
                shape(&s, *color, &mut inner);
            }
        }
        Kind::Drawing { shape: s, color } => shape(s, *color, &mut inner),
        Kind::Eyes { mood, color, .. } => shape(&super::shape::read(eyes_svg(*mood)), *color, &mut inner),
        Kind::Image { src, fit, ax, ay, blur, motion } => {
            let how = match fit {
                Fit::Cover => "cover",
                Fit::Contain => "contain",
                Fit::Fill => "fill",
            };
            let soft = if *blur > 0. { format!("filter:blur({blur}px);") } else { String::new() };
            let _ = motion == &Move::None;
            let round = item.look.as_ref().map(|l| corners(&l.corners)).unwrap_or_default();
            _ = write!(
                inner,
                "<img src=\"{}\" style=\"position:absolute;inset:0;width:100%;height:100%;object-fit:{how};object-position:{}% {}%;{soft}{round}\">",
                file(src, place),
                ax * 100.,
                ay * 100.
            );
        }
        Kind::Tile { src, tw, th, .. } => {
            _ = write!(css, "background:url('{}') 0 0 / {tw}px {th}px repeat-x;", file(src, place));
        }
        Kind::Toggle { on, color, off } => {
            _ = write!(css, "border-radius:{}px;background:{};", item.h / 2., if *on { color } else { off }.css());
            let knob = item.h - 4.;
            let left = if *on { item.w - knob - 2. } else { 2. };
            _ = write!(inner, "<i style=\"position:absolute;top:2px;left:{left}px;width:{knob}px;height:{knob}px;border-radius:{}px;background:#fff\"></i>", knob / 2.);
        }
        Kind::Spinner { color, width } => {
            _ = write!(
                inner,
                "<svg viewBox=\"0 0 18 18\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" style=\"position:absolute;inset:0;width:100%;height:100%\"><path d=\"M9 2a7 7 0 1 0 7 7\"></path></svg>",
                color.css(),
                width * 18. / item.w.max(1.)
            );
        }
        Kind::Input { text, hint, ink, hint_color, tint, line, focus, center, secure, multi, .. } => {
            let shown = if *secure { "\u{2022}".repeat(text.chars().count()) } else { text.clone() };
            let caret = if *focus {
                format!("<i style=\"display:inline-block;width:2px;height:20px;margin:0 1px 0 2px;vertical-align:-4px;border-radius:1px;background:{}\"></i>", tint.css())
            } else {
                String::new()
            };
            let body = if text.is_empty() {
                format!("{caret}<span style=\"color:{}\">{}</span>", hint_color.css(), esc(hint))
            } else {
                format!("{}{caret}", if *multi && !matches!(ink.face, Face::Mono | Face::MonoMedium) { mentions(&shown, *tint) } else { esc(&shown) })
            };
            let family = if matches!(ink.face, Face::Mono | Face::MonoMedium) { "'Geist Mono'" } else { "Geist" };
            let weight = match ink.face {
                Face::Medium | Face::MonoMedium => 500,
                Face::SemiBold => 600,
                Face::Bold => 700,
                _ => 400,
            };
            _ = write!(
                inner,
                "<div style=\"position:absolute;inset:0;overflow:hidden;font:{weight} {}px/{line}px {family},system-ui;letter-spacing:{}px;color:{};text-align:{};white-space:{};overflow-wrap:anywhere\">{body}</div>",
                ink.size,
                ink.track,
                ink.color.css(),
                if *center { "center" } else { "left" },
                if *multi { "pre-wrap" } else { "pre" }
            );
        }
        Kind::Scroll { cw, ch, axis, .. } => {
            css.push_str("overflow:hidden;");
            let at = (place.offset)(item.id);
            let (x, y) = if *axis == super::out::Axis::Across { (at, 0.) } else { (0., at) };
            _ = write!(inner, "<div style=\"position:absolute;left:{}px;top:{}px;width:{cw}px;height:{ch}px\">", -x, -y);
        }
        Kind::Web { html, pad_top, pad_bottom, .. } => {
            if let Some(h) = html {
                let room = format!("&lt;head><vouy-fonts>&lt;style>html{{padding:{pad_top}px 0 {pad_bottom}px!important}}&lt;/style>");
                _ = write!(inner, "<iframe srcdoc=\"{}\" style=\"position:absolute;inset:0;width:100%;height:100%;border:0\"></iframe>", esc(h).replacen("&lt;head>", &room, 1));
            }
        }
        Kind::Camera { .. } => css.push_str("background-color:#0b0b0c;"),
        Kind::Model { path, .. } => {
            _ = write!(inner, "<img src=\"{}\" style=\"position:absolute;inset:0;width:100%;height:100%;object-fit:contain\">", file(path, place));
        }
        Kind::Level { color, rest, bars, width } => {
            let step = item.w / *bars as f32;
            for i in 0..*bars {
                let n = i as f32;
                let high = 5. + (item.h - 5.) * ((n * 0.62).sin() * (n * 0.23 + 0.4).cos()).abs();
                let c = if (i as f32) < *bars as f32 * 0.77 { color } else { rest };
                _ = write!(
                    inner,
                    "<i style=\"position:absolute;left:{}px;top:{}px;width:{width}px;height:{high}px;border-radius:{}px;background:{}\"></i>",
                    n * step,
                    (item.h - high) / 2.,
                    width / 2.,
                    c.css()
                );
            }
        }
    }
    let shift = edge.map(|e| format!("<div style=\"position:absolute;left:{}px;top:{}px;right:{}px;bottom:{}px\">", -e.left, -e.top, -e.right, -e.bottom));
    _ = write!(out, "<div style=\"{css}\"{}>", if item.label.is_empty() { String::new() } else { format!(" aria-label=\"{}\"", esc(&item.label)) });
    if let Some(s) = &shift {
        out.push_str(s);
    }
    out.push_str(&inner);
    for kid in kids.get(&item.id).into_iter().flatten() {
        one(kid, kids, place, out);
    }
    if matches!(item.kind, Kind::Scroll { .. }) {
        out.push_str("</div>");
    }
    if shift.is_some() {
        out.push_str("</div>");
    }
    out.push_str("</div>");
}

pub fn body(items: &[Arc<Item>], place: &Place) -> String {
    let mut kids: HashMap<u64, Vec<Arc<Item>>> = HashMap::new();
    for item in items {
        kids.entry(item.parent).or_default().push(item.clone());
    }
    let mut out = String::new();
    for item in kids.get(&0).into_iter().flatten() {
        one(item, &kids, place, &mut out);
    }
    out
}

pub fn page(layers: &[String], w: f32, h: f32, fonts: &str) -> String {
    let face = |name: &str, family: &str, weight: u16| format!("@font-face{{font-family:'{family}';font-weight:{weight};src:url('file://{fonts}/{name}.ttf')}}");
    let css = [
        face("Geist-Regular", "Geist", 400),
        face("Geist-Medium", "Geist", 500),
        face("Geist-SemiBold", "Geist", 600),
        face("Geist-Bold", "Geist", 700),
        face("GeistMono-Regular", "Geist Mono", 400),
        face("GeistMono-Medium", "Geist Mono", 500),
    ]
    .concat();
    let layers: String = layers.iter().map(|l| format!("<div style=\"position:absolute;inset:0\">{l}</div>")).collect();
    let layers = layers.replace("<vouy-fonts>", &esc(&format!("<style>{css}</style>")));
    format!("<!doctype html><meta charset=\"utf-8\"><style>{css}body{{margin:0;background:#000;font:400 16px/24px Geist;letter-spacing:-.16px}}*{{-webkit-font-smoothing:auto}}</style><div data-size=\"{w}x{h}\" style=\"position:relative;width:{w}px;height:{h}px;overflow:hidden\">{layers}</div>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_pages_get_the_fonts_and_text_stays_text() {
        let typed = esc("<vouy-fonts> in a message");
        let web = esc("<!doctype html><html><head><title>x</title></head><body>hi</body></html>").replacen("&lt;head>", "&lt;head><vouy-fonts>", 1);
        let out = page(&[typed.clone(), format!("<iframe srcdoc=\"{web}\"></iframe>")], 390., 844., "/f");
        assert!(out.contains(&typed));
        assert!(!out.contains("<vouy-fonts>"));
        assert!(out.contains("&lt;head>&lt;style>@font-face{font-family:'Geist'"));
        assert!(!out.contains('\u{1}'));
    }
}
