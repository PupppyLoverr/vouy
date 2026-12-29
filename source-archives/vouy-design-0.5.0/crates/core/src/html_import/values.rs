//! Lengths, colours, gradients and shadows as CSS writes them.

use vds_doc::{Color, Effect, GradientStop, Paint, PaintKind, Vec2};

use super::css::Screen;
pub use crate::markup::values::split;

/// What relative lengths are relative to.
#[derive(Clone, Copy)]
pub struct Ctx {
    pub font: f32,
    pub root: f32,
    pub screen: Screen,
}

/// Pixels and a share of the side of the element around it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Len {
    pub px: f32,
    pub share: f32,
}

impl Len {
    pub fn of(self, side: f32) -> f32 {
        self.px + self.share * side
    }
}

const MAX_BRACKETS: usize = 24;
const LIMIT: f32 = 1e6;

pub fn number(text: &str) -> Option<f32> {
    let text = text.trim();
    let plain = text.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E'));
    text.parse::<f32>().ok().filter(|v| plain && v.is_finite()).map(|v| v.clamp(-1e9, 1e9))
}

pub fn length(text: &str, ctx: &Ctx) -> Option<Len> {
    let v = term(text.trim(), ctx, 0)?;
    let good = v.0.px.is_finite() && v.0.share.is_finite();
    // A bare number is only a length when it is zero.
    (good && (!v.1 || v.0.px == 0.)).then(|| Len { px: v.0.px.clamp(-LIMIT, LIMIT), share: v.0.share.clamp(-1e4, 1e4) })
}

/// A term, and whether it is a number without a unit.
fn term(text: &str, ctx: &Ctx, depth: usize) -> Option<(Len, bool)> {
    let text = text.trim();
    if depth > MAX_BRACKETS {
        return None;
    }
    if let Some(call) = text.strip_suffix(')') {
        let (name, inside) = call.split_once('(')?;
        let list = || split(inside, ',').into_iter().map(|t| sum(t, ctx, depth + 1)).collect::<Option<Vec<_>>>();
        // Shares are weighed with the width of the screen, which is what they usually are of.
        let weight = |l: &(Len, bool)| l.0.of(ctx.screen.width);
        return match name.trim().to_ascii_lowercase().as_str() {
            "" | "calc" => sum(inside, ctx, depth + 1),
            "min" => list()?.into_iter().min_by(|a, b| weight(a).total_cmp(&weight(b))),
            "max" => list()?.into_iter().max_by(|a, b| weight(a).total_cmp(&weight(b))),
            "clamp" => {
                let [low, v, high] = list()?.try_into().ok()?;
                let v = if weight(&v) > weight(&high) { high } else { v };
                Some(if weight(&v) < weight(&low) { low } else { v })
            }
            _ => None,
        };
    }
    if let Some(v) = number(text) {
        return Some((Len { px: v, share: 0. }, true));
    }
    let at = text.find(|c: char| c.is_ascii_alphabetic() || c == '%')?;
    let v = number(&text[..at])?;
    let px = |v: f32| Some((Len { px: v, share: 0. }, false));
    let (w, h) = (ctx.screen.width, ctx.screen.height);
    match text[at..].to_ascii_lowercase().as_str() {
        "px" => px(v),
        "rem" => px(v * ctx.root),
        "em" => px(v * ctx.font),
        "%" => Some((Len { px: 0., share: v / 100. }, false)),
        "vw" | "dvw" | "svw" | "lvw" | "vi" | "cqw" | "cqi" => px(v * w / 100.),
        "vh" | "dvh" | "svh" | "lvh" | "vb" | "cqh" => px(v * h / 100.),
        "vmin" => px(v * w.min(h) / 100.),
        "vmax" => px(v * w.max(h) / 100.),
        "ch" => px(v * ctx.font * 0.65),
        "ex" => px(v * ctx.font * 0.53),
        "pt" => px(v * 4. / 3.),
        "in" => px(v * 96.),
        "cm" => px(v * 96. / 2.54),
        "mm" => px(v * 9.6 / 2.54),
        _ => None,
    }
}

/// `a + b * c`, where plus and minus need spaces around them.
fn sum(text: &str, ctx: &Ctx, depth: usize) -> Option<(Len, bool)> {
    let mut total: Option<(Len, bool)> = None;
    let mut sign = 1.;
    let mut now: Option<(Len, bool)> = None;
    let mut op = ' ';
    // Times and divided by may stand without spaces.
    let mut spaced = String::with_capacity(text.len() + 8);
    let mut inner = 0;
    for c in text.chars() {
        match c {
            '(' => inner += 1,
            ')' => inner -= 1,
            _ => {}
        }
        if inner == 0 && matches!(c, '*' | '/') {
            spaced.extend([' ', c, ' ']);
        } else {
            spaced.push(c);
        }
    }
    let add = |total: Option<(Len, bool)>, sign: f32, v: (Len, bool)| {
        let t = total.unwrap_or((Len::default(), v.1));
        (Len { px: t.0.px + sign * v.0.px, share: t.0.share + sign * v.0.share }, t.1 && v.1)
    };
    for word in split(&spaced, ' ') {
        match word {
            "+" | "-" => {
                total = Some(add(total, sign, now.take()?));
                sign = if word == "+" { 1. } else { -1. };
                op = ' ';
            }
            "*" => op = '*',
            "/" => op = '/',
            word => {
                let v = term(word, ctx, depth + 1)?;
                now = Some(match (now, op) {
                    (None, _) => v,
                    (Some(a), '*') if v.1 => (Len { px: a.0.px * v.0.px, share: a.0.share * v.0.px }, a.1),
                    (Some(a), '*') if a.1 => (Len { px: v.0.px * a.0.px, share: v.0.share * a.0.px }, v.1),
                    (Some(a), '/') if v.1 && v.0.px != 0. => (Len { px: a.0.px / v.0.px, share: a.0.share / v.0.px }, a.1),
                    _ => return None,
                });
                op = ' ';
            }
        }
    }
    Some(add(total, sign, now?))
}

/// A number, also as a calculation.
pub fn plain(text: &str, ctx: &Ctx) -> Option<f32> {
    term(text, ctx, 0).filter(|v| v.1).map(|v| v.0.px)
}

const NAMES: &str = "\
aliceblue f0f8ff antiquewhite faebd7 aqua 00ffff aquamarine 7fffd4 azure f0ffff beige f5f5dc bisque ffe4c4 black 000000 blanchedalmond ffebcd blue \
0000ff blueviolet 8a2be2 brown a52a2a burlywood deb887 cadetblue 5f9ea0 chartreuse 7fff00 chocolate d2691e coral ff7f50 cornflowerblue 6495ed cornsilk \
fff8dc crimson dc143c cyan 00ffff darkblue 00008b darkcyan 008b8b darkgoldenrod b8860b darkgray a9a9a9 darkgreen 006400 darkgrey a9a9a9 darkkhaki \
bdb76b darkmagenta 8b008b darkolivegreen 556b2f darkorange ff8c00 darkorchid 9932cc darkred 8b0000 darksalmon e9967a darkseagreen 8fbc8f darkslateblue \
483d8b darkslategray 2f4f4f darkslategrey 2f4f4f darkturquoise 00ced1 darkviolet 9400d3 deeppink ff1493 deepskyblue 00bfff dimgray 696969 dimgrey \
696969 dodgerblue 1e90ff firebrick b22222 floralwhite fffaf0 forestgreen 228b22 fuchsia ff00ff gainsboro dcdcdc ghostwhite f8f8ff gold ffd700 \
goldenrod daa520 gray 808080 green 008000 greenyellow adff2f grey 808080 honeydew f0fff0 hotpink ff69b4 indianred cd5c5c indigo 4b0082 ivory fffff0 \
khaki f0e68c lavender e6e6fa lavenderblush fff0f5 lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 lightcoral f08080 lightcyan e0ffff \
lightgoldenrodyellow fafad2 lightgray d3d3d3 lightgreen 90ee90 lightgrey d3d3d3 lightpink ffb6c1 lightsalmon ffa07a lightseagreen 20b2aa lightskyblue \
87cefa lightslategray 778899 lightslategrey 778899 lightsteelblue b0c4de lightyellow ffffe0 lime 00ff00 limegreen 32cd32 linen faf0e6 magenta ff00ff \
maroon 800000 mediumaquamarine 66cdaa mediumblue 0000cd mediumorchid ba55d3 mediumpurple 9370db mediumseagreen 3cb371 mediumslateblue 7b68ee \
mediumspringgreen 00fa9a mediumturquoise 48d1cc mediumvioletred c71585 midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 moccasin ffe4b5 \
navajowhite ffdead navy 000080 oldlace fdf5e6 olive 808000 olivedrab 6b8e23 orange ffa500 orangered ff4500 orchid da70d6 palegoldenrod eee8aa \
palegreen 98fb98 paleturquoise afeeee palevioletred db7093 papayawhip ffefd5 peachpuff ffdab9 peru cd853f pink ffc0cb plum dda0dd powderblue b0e0e6 \
purple 800080 rebeccapurple 663399 red ff0000 rosybrown bc8f8f royalblue 4169e1 saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 seagreen 2e8b57 \
seashell fff5ee sienna a0522d silver c0c0c0 skyblue 87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 snow fffafa springgreen 00ff7f steelblue \
4682b4 tan d2b48c teal 008080 thistle d8bfd8 tomato ff6347 turquoise 40e0d0 violet ee82ee wheat f5deb3 white ffffff whitesmoke f5f5f5 yellow ffff00 \
yellowgreen 9acd32 canvas ffffff canvastext 000000 ";

pub fn color(text: &str, current: Color) -> Option<Color> {
    color_in(text, current, 0)
}

fn color_in(text: &str, current: Color, depth: usize) -> Option<Color> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return if hex.bytes().all(|b| b.is_ascii_hexdigit()) { Color::from_hex(hex) } else { None };
    }
    let text = text.to_ascii_lowercase();
    let Some((name, inside)) = text.strip_suffix(')').and_then(|t| t.split_once('(')) else {
        return match text.as_str() {
            "transparent" => Some(Color::TRANSPARENT),
            "currentcolor" => Some(current),
            t => {
                let mut words = NAMES.split_ascii_whitespace();
                while let (Some(n), Some(hex)) = (words.next(), words.next()) {
                    if n == t {
                        return Color::from_hex(hex);
                    }
                }
                None
            }
        };
    };
    if name == "color-mix" {
        let [space, a, b] = split(inside, ',').try_into().ok()?;
        if depth > 8 {
            return None;
        }
        let one = |t: &str| {
            let words = split(t, ' ');
            let share = words.iter().find_map(|w| number(w.strip_suffix('%')?)).map(|v| (v / 100.).clamp(0., 1.));
            let name: Vec<&str> = words.into_iter().filter(|w| !w.ends_with('%')).collect();
            Some((color_in(&name.join(" "), current, depth + 1)?, share))
        };
        let ((a, pa), (b, pb)) = (one(a)?, one(b)?);
        let (pa, pb) = match (pa, pb) {
            (None, None) => (0.5, 0.5),
            (Some(a), None) => (a, 1. - a),
            (None, Some(b)) => (1. - b, b),
            (Some(a), Some(b)) => (a, b),
        };
        let total = pa + pb;
        if total <= 0. {
            return None;
        }
        let alpha = (a.a * pa + b.a * pb) / total;
        let mix =
            |x: [f32; 3], y: [f32; 3]| std::array::from_fn::<f32, 3, _>(|i| if alpha > 0. { (x[i] * a.a * pa + y[i] * b.a * pb) / total / alpha } else { 0. });
        let c =
            if space.contains("oklab") || space.contains("oklch") { from_oklab(mix(to_oklab(a), to_oklab(b))) } else { mix([a.r, a.g, a.b], [b.r, b.g, b.b]) };
        return Some(Color { r: c[0].clamp(0., 1.), g: c[1].clamp(0., 1.), b: c[2].clamp(0., 1.), a: (alpha * total.min(1.)).clamp(0., 1.) });
    }
    let mut parts: Vec<&str> = inside.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
    if name == "color" {
        if !matches!(parts.first(), Some(&"srgb" | &"display-p3")) {
            return None;
        }
        parts.remove(0);
    }
    // A number, or a share of `full`.
    let value = |i: usize, full: f32| {
        let t = parts.get(i)?;
        match t.strip_suffix('%') {
            Some(p) => number(p).map(|v| v / 100. * full),
            None if *t == "none" => Some(0.),
            None => number(t),
        }
    };
    let turn = |i: usize| angle(parts.get(i)?);
    let alpha = if parts.len() > 3 { value(3, 1.)?.clamp(0., 1.) } else { 1. };
    let c = match name {
        "rgb" | "rgba" => [value(0, 255.)? / 255., value(1, 255.)? / 255., value(2, 255.)? / 255.],
        "color" => [value(0, 1.)?, value(1, 1.)?, value(2, 1.)?],
        "hsl" | "hsla" => {
            let share = |i: usize| value(i, 100.).map(|v| (v / 100.).clamp(0., 1.));
            let (h, s, l) = (turn(0)?, share(1)?, share(2)?);
            let part = |n: f32| {
                let k = (n + h / 30.).rem_euclid(12.);
                l - s * l.min(1. - l) * (k - 3.).min(9. - k).clamp(-1., 1.)
            };
            [part(0.), part(8.), part(4.)]
        }
        "oklch" => {
            let (l, c, h) = (value(0, 1.)?, value(1, 0.4)?, turn(2)?.to_radians());
            from_oklab([l, c * h.cos(), c * h.sin()])
        }
        "oklab" => from_oklab([value(0, 1.)?, value(1, 0.4)?, value(2, 0.4)?]),
        _ => return None,
    };
    Some(Color { r: c[0].clamp(0., 1.), g: c[1].clamp(0., 1.), b: c[2].clamp(0., 1.), a: alpha })
}

fn from_oklab([l, a, b]: [f32; 3]) -> [f32; 3] {
    let x = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let y = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let z = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let curve = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
    [
        curve(4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z),
        curve(-1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z),
        curve(-0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z),
    ]
}

fn to_oklab(c: Color) -> [f32; 3] {
    let line = |v: f32| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let (r, g, b) = (line(c.r), line(c.g), line(c.b));
    let x = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let y = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let z = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * x + 0.793_617_8 * y - 0.004_072_047 * z,
        1.977_998_5 * x - 2.428_592_2 * y + 0.450_593_7 * z,
        0.025_904_037 * x + 0.782_771_77 * y - 0.808_675_77 * z,
    ]
}

/// Degrees.
pub fn angle(text: &str) -> Option<f32> {
    let text = text.trim();
    let unit = |u: &str| text.strip_suffix(u).and_then(number);
    unit("deg")
        .or_else(|| unit("grad").map(|v| v * 0.9))
        .or_else(|| unit("rad").map(f32::to_degrees))
        .or_else(|| unit("turn").map(|v| v * 360.))
        .or_else(|| number(text))
}

/// The address in the first `url()`.
pub fn url(text: &str) -> Option<String> {
    let at = text.find("url(")?;
    let inside = text[at + 4..].trim_start();
    let quote = inside.chars().next().filter(|c| matches!(c, '"' | '\''));
    let end = inside.get(quote.map_or(0, |_| 1)..)?.find(quote.unwrap_or(')')).map(|i| i + quote.map_or(0, |_| 1))?;
    Some(inside[quote.map_or(0, |_| 1)..end].trim().to_string())
}

/// Where a gradient or a picture sits, as shares of the free room.
pub fn place(text: &str, size: Vec2, ctx: &Ctx) -> Vec2 {
    let mut at: [Option<f32>; 2] = [None, None];
    for word in split(text, ' ') {
        match word {
            "left" => at[0] = Some(0.),
            "right" => at[0] = Some(1.),
            "top" => at[1] = Some(0.),
            "bottom" => at[1] = Some(1.),
            "center" => {
                let i = usize::from(at[0].is_some());
                at[i] = Some(0.5);
            }
            w => {
                let i = usize::from(at[0].is_some());
                let side = if i == 0 { size.x } else { size.y };
                at[i] = length(w, ctx).map(|l| l.share + l.px / side.max(1.)).or(at[i]);
            }
        }
    }
    Vec2::new(at[0].unwrap_or(0.5), at[1].unwrap_or(0.5))
}

/// A gradient as a paint for a box of this size.
pub fn gradient(text: &str, size: Vec2, ctx: &Ctx, current: Color) -> Option<Paint> {
    let (name, inside) = text.trim().strip_suffix(')')?.split_once('(')?;
    let name = name.trim().trim_start_matches("-webkit-").trim_start_matches("repeating-");
    let (w, h) = (size.x.max(1.), size.y.max(1.));
    let mut parts = split(inside, ',');
    let first = *parts.first()?;
    let has_head = color(split(first, ' ').first()?, current).is_none();
    let head = if has_head { parts.remove(0) } else { "" };
    // "in oklab" says how colours are mixed.
    let head = split(head, ' ').join(" ");
    let head = head.split(" in ").next().unwrap_or_default().trim();
    let head = if head.starts_with("in ") { "" } else { head };
    let (kind, reach) = match name {
        "linear-gradient" => {
            let deg = match head.strip_prefix("to ") {
                Some(to) => {
                    let x = f32::from(u8::from(to.contains("right"))) - f32::from(u8::from(to.contains("left")));
                    let y = f32::from(u8::from(to.contains("bottom"))) - f32::from(u8::from(to.contains("top")));
                    // Towards a corner, the line of the middle colour runs through the two others.
                    if x != 0. && y != 0. { (x * h).atan2(-y * w).to_degrees() } else { x.atan2(-y).to_degrees() }
                }
                None => angle(head).unwrap_or(180.),
            };
            let (sin, cos) = deg.to_radians().sin_cos();
            let reach = (w * sin).abs() + (h * cos).abs();
            let from = (w / 2. - sin * reach / 2., h / 2. + cos * reach / 2.);
            let at = |x: f32, y: f32| Vec2::new(x / w, y / h);
            (0, ([at(from.0, from.1), at(from.0 + sin * reach, from.1 - cos * reach), at(from.0 + cos * reach / 2., from.1 + sin * reach / 2.)], reach))
        }
        "radial-gradient" => {
            let (shape, at) = head.split_once("at ").map_or((head, ""), |(a, b)| (a, b));
            let c = place(at, size, ctx);
            let far = (c.x.max(1. - c.x) * w, c.y.max(1. - c.y) * h);
            let near = (c.x.min(1. - c.x) * w, c.y.min(1. - c.y) * h);
            let sizes: Vec<f32> = split(shape, ' ').iter().filter_map(|t| length(t, ctx)).enumerate().map(|(i, l)| l.of(if i == 0 { w } else { h })).collect();
            let circle = shape.contains("circle") || sizes.len() == 1;
            let (x, y) = match (sizes.as_slice(), circle) {
                ([x, y, ..], _) => (*x, *y),
                ([r], _) => (*r, *r),
                (_, true) if shape.contains("closest-side") => (near.0.min(near.1), near.0.min(near.1)),
                (_, true) if shape.contains("farthest-side") => (far.0.max(far.1), far.0.max(far.1)),
                (_, true) => (far.0.hypot(far.1), far.0.hypot(far.1)),
                _ if shape.contains("closest-side") => near,
                _ if shape.contains("farthest-side") => far,
                _ => (far.0 * std::f32::consts::SQRT_2, far.1 * std::f32::consts::SQRT_2),
            };
            let (x, y) = (x.max(0.01), y.max(0.01));
            (1, ([c, Vec2::new(c.x + x / w, c.y), Vec2::new(c.x, c.y + y / h)], x))
        }
        "conic-gradient" => {
            let (from, at) = head.split_once("at ").map_or((head, ""), |(a, b)| (a, b));
            let c = place(at, size, ctx);
            let deg = from.trim().strip_prefix("from ").and_then(angle).unwrap_or(0.);
            let (sin, cos) = deg.to_radians().sin_cos();
            let r = w.max(h) / 2.;
            (2, ([c, Vec2::new(c.x + sin * r / w, c.y - cos * r / h), Vec2::new(c.x + cos * r / w, c.y + sin * r / h)], 360.))
        }
        _ => return None,
    };
    let (handles, reach) = reach;
    let mut stops: Vec<(Option<f32>, Color)> = Vec::new();
    for part in parts.iter().take(64) {
        let words = split(part, ' ');
        let spot = |t: &str| {
            if kind == 2 {
                angle(t.strip_suffix('%').map(|p| format!("{}deg", number(p).unwrap_or(0.) * 3.6)).as_deref().unwrap_or(t)).map(|d| d / 360.)
            } else {
                length(t, ctx).map(|l| l.of(reach) / reach.max(0.01))
            }
        };
        let Some(c) = words.iter().find_map(|w| color(w, current)) else { continue };
        let spots: Vec<f32> = words.iter().filter(|w| color(w, current).is_none()).filter_map(|w| spot(w)).collect();
        if spots.is_empty() {
            stops.push((None, c));
        }
        stops.extend(spots.into_iter().map(|s| (Some(s), c)));
    }
    if stops.is_empty() {
        return None;
    }
    let last = stops.len() - 1;
    stops[0].0.get_or_insert(0.);
    stops[last].0.get_or_insert(1.);
    let mut from = 0;
    let mut low = stops[0].0.unwrap_or(0.);
    for i in 1..stops.len() {
        if let Some(v) = stops[i].0 {
            let v = v.max(low);
            for (j, stop) in stops.iter_mut().enumerate().take(i).skip(from + 1) {
                stop.0 = Some(low + (v - low) * (j - from) as f32 / (i - from) as f32);
            }
            stops[i].0 = Some(v);
            (from, low) = (i, v);
        }
    }
    // CSS fades to transparent without passing through black.
    for i in 0..stops.len() {
        if stops[i].1.a == 0. {
            let near = [i.checked_sub(1), Some(i + 1)].into_iter().flatten().filter_map(|j| stops.get(j)).find(|s| s.1.a > 0.);
            if let Some(c) = near.map(|s| s.1) {
                stops[i].1 = c.with_alpha(0.);
            }
        }
    }
    let mut handles = handles;
    let (a, b) = (stops[0].0.unwrap_or(0.), stops[last].0.unwrap_or(1.));
    // Stops outside of the box stretch the line instead, because places go from 0 to 1.
    let (a, b) = if kind == 0 && (a < 0. || b > 1.) && b > a { (a.min(0.), b.max(1.)) } else { (0., if kind == 1 && b > 1. { b } else { 1. }) };
    let along = |h: [Vec2; 3], i: usize, t: f32| Vec2::new(h[0].x + (h[i].x - h[0].x) * t, h[0].y + (h[i].y - h[0].y) * t);
    if (a, b) != (0., 1.) {
        let old = handles;
        handles[1] = along(old, 1, b);
        if kind == 1 {
            handles[2] = along(old, 2, b);
        } else {
            handles[0] = along(old, 1, a);
            handles[2] = Vec2::new(old[2].x + handles[0].x - old[0].x, old[2].y + handles[0].y - old[0].y);
        }
    }
    let stops = stops.into_iter().map(|(p, color)| GradientStop { pos: ((p.unwrap_or(0.) - a) / (b - a)).clamp(0., 1.), color }).collect();
    let kind = match kind {
        0 => PaintKind::LinearGradient { handles, stops },
        1 => PaintKind::RadialGradient { handles, stops },
        _ => PaintKind::AngularGradient { handles, stops },
    };
    Some(Paint { kind, ..Paint::solid(Color::BLACK) })
}

pub fn shadows(text: &str, ctx: &Ctx, current: Color) -> Vec<Effect> {
    let one = |t: &&str| {
        let words = split(t, ' ');
        let inset = words.contains(&"inset");
        let v: Vec<f32> = words.iter().filter_map(|w| length(w, ctx)).map(|l| l.px).collect();
        let color = words.iter().filter(|w| length(w, ctx).is_none()).find_map(|w| color(w, current)).unwrap_or(current);
        if v.len() < 2 || color.a == 0. {
            return None;
        }
        let (offset, radius, spread) = (Vec2::new(v[0], v[1]), v.get(2).copied().unwrap_or(0.).max(0.), v.get(3).copied().unwrap_or(0.));
        if v.iter().all(|v| *v == 0.) {
            return None;
        }
        Some(if inset {
            Effect::InnerShadow { color, offset, radius, spread, visible: true }
        } else {
            Effect::DropShadow { color, offset, radius, spread, visible: true, show_behind: false }
        })
    };
    // CSS lists the one on top first.
    split(text, ',').iter().take(16).filter_map(one).collect::<Vec<_>>().into_iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTX: Ctx = Ctx { font: 20., root: 16., screen: Screen { width: 1000., height: 800. } };

    #[test]
    fn lengths() {
        for (text, px, share) in [
            ("12px", 12., 0.),
            ("1.5rem", 24., 0.),
            ("2em", 40., 0.),
            ("50%", 0., 0.5),
            ("10vw", 100., 0.),
            ("0", 0., 0.),
            ("calc(100% - 2 * 16px)", -32., 1.),
            ("calc((100px + 20px)/2)", 60., 0.),
            ("calc(1rem*-1)", -16., 0.),
            ("clamp(10px, 5vw + 1px, 40px)", 40., 0.),
            ("min(100%, 600px)", 600., 0.),
            ("max(20px, calc((100% - 800px) / 2))", -400., 0.5),
        ] {
            let l = length(text, &CTX).unwrap_or_else(|| panic!("{text}"));
            assert!((l.px - px).abs() < 0.01 && (l.share - share).abs() < 1e-4, "{text}: {l:?}");
        }
        for bad in
            ["", "12", "auto", "px", "calc(", "calc()", "calc(1px +)", "calc(1px * 2px)", "1e99px", "NaNpx", "infpx", &"calc(".repeat(500), "calc(1px/0)"]
        {
            assert_eq!(length(bad, &CTX).filter(|l| !l.px.is_finite()), None, "{bad}");
        }
        assert_eq!(length("12", &CTX), None);
    }

    #[test]
    fn colors() {
        for (text, hex) in [
            ("#F00", "FF0000"),
            ("RebeccaPurple", "663399"),
            ("rgb(10 20 30 / 50%)", "0A141E"),
            ("hsl(210, 100%, 50%)", "0080FF"),
            ("hsl(120deg 100% 25%)", "008000"),
            ("oklch(62.8% 0.2577 29.23)", "FF0000"),
            ("color-mix(in srgb, red 25%, blue)", "4000BF"),
            ("currentColor", "000000"),
        ] {
            assert_eq!(color(text, Color::BLACK).unwrap().to_hex(), hex, "{text}");
        }
        assert!((color("rgb(10 20 30 / 50%)", Color::BLACK).unwrap().a - 0.5).abs() < 1e-6);
        for bad in ["", "#", "#12", "#é", "blurple", "rgb(1)", "hsl(", "color-mix(in srgb, red)"] {
            assert!(color(bad, Color::BLACK).is_none(), "{bad}");
        }
    }

    #[test]
    fn gradients() {
        let size = Vec2::new(200., 100.);
        let p = gradient("linear-gradient(90deg, red, transparent 50%, blue)", size, &CTX, Color::BLACK).unwrap();
        let PaintKind::LinearGradient { handles, stops } = p.kind else { panic!() };
        assert!((handles[0].x).abs() < 1e-4 && (handles[1].x - 1.).abs() < 1e-4 && (handles[0].y - 0.5).abs() < 1e-4);
        assert_eq!((stops[1].pos, stops[1].color.r, stops[1].color.a), (0.5, 1., 0.));
        let p = gradient("radial-gradient(circle at top left, #fff, #000)", size, &CTX, Color::BLACK).unwrap();
        let PaintKind::RadialGradient { handles, .. } = p.kind else { panic!() };
        assert!((handles[1].x * 200. - 223.6).abs() < 0.1 && handles[0] == Vec2::ZERO);
        for bad in ["linear-gradient()", "linear-gradient(", "x(red)", "linear-gradient(90deg)"] {
            assert!(gradient(bad, size, &CTX, Color::BLACK).is_none(), "{bad}");
        }
    }

    #[test]
    fn shadows_are_read() {
        let all = shadows("0 1px 2px rgba(0,0,0,.5), inset 0 0 0 1px red, 0 0 #0000", &CTX, Color::BLACK);
        assert_eq!(all.len(), 2);
        assert!(matches!(all[0], Effect::InnerShadow { spread, .. } if spread == 1.));
        assert!(matches!(all[1], Effect::DropShadow { radius, .. } if radius == 2.));
        assert_eq!(url("url( 'a b.png' ) x").as_deref(), Some("a b.png"));
        assert_eq!(url("url(").as_deref(), None);
    }
}
