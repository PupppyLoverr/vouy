//! Contrast, tints and shades, and the main colours of a picture. Lightness is that of OKLCH, which
//! follows the eye better than HSL.

use std::collections::HashMap;

use vds_doc::{Color, PaintKind, VariableKind, VariableValue};

use super::*;

/// The steps of a scale, from the lightest to the darkest.
pub const STEPS: [u16; 11] = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950];
const LIGHT: [f32; 11] = [0.977, 0.950, 0.900, 0.830, 0.745, 0.655, 0.570, 0.490, 0.415, 0.350, 0.265];
const VIVID: [f32; 11] = [0.12, 0.24, 0.44, 0.68, 0.88, 1.0, 1.0, 0.94, 0.82, 0.68, 0.52];
/// Collection for colours that these tools add.
const COLLECTION: &str = "Colors";
const MAX_SAMPLES: u32 = 40_000;

/// Lightness from 0 to 1, chroma, and hue in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn curved(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 }
}

fn oklab(c: Color) -> [f32; 3] {
    let (r, g, b) = (linear(c.r), linear(c.g), linear(c.b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

pub fn to_oklch(c: Color) -> Oklch {
    let [l, a, b] = oklab(c);
    Oklch { l, c: a.hypot(b), h: b.atan2(a) }
}

fn exact(o: Oklch) -> Color {
    let (a, b) = (o.c * o.h.cos(), o.c * o.h.sin());
    let l = (o.l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (o.l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (o.l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    Color {
        r: curved(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s),
        g: curved(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s),
        b: curved(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s),
        a: 1.,
    }
}

/// The colour on a screen. One that is too vivid for it loses chroma and keeps its hue and lightness.
pub fn from_oklch(o: Oklch) -> Color {
    let fits = |c: Color| [c.r, c.g, c.b].iter().all(|v| (-0.001..=1.001).contains(v));
    let clip = |c: Color| Color { r: c.r.clamp(0., 1.), g: c.g.clamp(0., 1.), b: c.b.clamp(0., 1.), a: 1. };
    let o = Oklch { l: o.l.clamp(0., 1.), ..o };
    if fits(exact(o)) {
        return clip(exact(o));
    }
    let (mut low, mut high) = (0., o.c);
    for _ in 0..18 {
        let mid = (low + high) / 2.;
        if fits(exact(Oklch { c: mid, ..o })) { low = mid } else { high = mid }
    }
    clip(exact(Oklch { c: low, ..o }))
}

/// The colours of a text and of what is behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Legible {
    pub front: Color,
    pub back: Color,
    pub ratio: f32,
    /// WCAG asks less of large text.
    pub large: bool,
}

impl Legible {
    /// The contrast of level AA.
    pub fn needs(&self) -> f32 {
        if self.large { 3. } else { 4.5 }
    }

    /// The contrast of level AAA.
    pub fn best(&self) -> f32 {
        if self.large { 4.5 } else { 7. }
    }
}

/// `top` as it looks on an opaque colour.
pub fn over(top: Color, below: Color) -> Color {
    let mix = |t: f32, b: f32| t * top.a + b * (1. - top.a);
    Color { r: mix(top.r, below.r), g: mix(top.g, below.g), b: mix(top.b, below.b), a: 1. }
}

/// The contrast of WCAG, from 1 to 21.
pub fn contrast(front: Color, back: Color) -> f32 {
    let light = |c: Color| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
    let (a, b) = (light(over(front, back)), light(back));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The colour closest to `front` that has at least this contrast on `back`. Only its lightness changes,
/// and its chroma where the screen cannot show it. `None` when neither black nor white would do.
pub fn readable(front: Color, back: Color, least: f32) -> Option<Color> {
    let start = to_oklch(front);
    // Rounded to what a hex code can say, so that the copied colour passes too.
    let at = |l: f32| Color::from_hex(&from_oklch(Oklch { l, ..start }).to_hex()).unwrap_or(front);
    if contrast(front.with_alpha(1.), back) >= least {
        return Some(front.with_alpha(1.));
    }
    (1..=400).map(|i| i as f32 / 400.).find_map(|by| {
        let near = [start.l - by, start.l + by].into_iter().filter(|l| (0. ..=1.).contains(l)).map(at);
        near.filter(|c| contrast(*c, back) >= least).max_by(|a, b| contrast(*a, back).total_cmp(&contrast(*b, back)))
    })
}

/// Tints and shades around a colour, which is one of the steps itself.
pub fn scale(base: Color) -> [(u16, Color); 11] {
    let base = base.with_alpha(1.);
    let o = to_oklch(base);
    let at = (0..11).min_by(|a, b| (LIGHT[*a] - o.l).abs().total_cmp(&(LIGHT[*b] - o.l).abs())).unwrap_or(5);
    let off = o.l - LIGHT[at];
    std::array::from_fn(|i| {
        if i == at {
            return (STEPS[i], base);
        }
        // The neighbours move along with the base, the ends stay where they are.
        let room = if i < at { i as f32 / at as f32 } else { (10 - i) as f32 / (10 - at) as f32 };
        let c = o.c * (VIVID[i] / VIVID[at]).min(1.6);
        (STEPS[i], from_oklch(Oklch { l: LIGHT[i] + off * room, c, h: o.h }))
    })
}

/// What people call a colour, for names.
pub fn hue_name(c: Color) -> &'static str {
    let o = to_oklch(c);
    if o.c < 0.03 {
        return "Gray";
    }
    match o.h.to_degrees().rem_euclid(360.) {
        h if !(12. ..345.).contains(&h) => "Pink",
        h if h < 40. => "Red",
        h if h < 75. => "Orange",
        h if h < 115. => "Yellow",
        h if h < 160. => "Green",
        h if h < 215. => "Teal",
        h if h < 275. => "Blue",
        h if h < 320. => "Purple",
        _ => "Pink",
    }
}

/// The main colours of a picture, the most common first.
pub fn palette(bytes: &[u8], count: usize) -> EditResult<Vec<Color>> {
    super::media::check_image(bytes)?;
    let picture = image::load_from_memory(bytes).map_err(|_| EditError::invalid("The image cannot be read."))?.to_rgba8();
    let step = (picture.width() as u64 * picture.height() as u64).div_ceil(MAX_SAMPLES as u64).max(1) as usize;
    let mut bins: HashMap<[u8; 3], ([f64; 3], f64)> = HashMap::new();
    for p in picture.pixels().step_by(step).filter(|p| p.0[3] > 127) {
        let [r, g, b, _] = p.0;
        let (sum, n) = bins.entry([r >> 4, g >> 4, b >> 4]).or_default();
        (sum[0], sum[1], sum[2]) = (sum[0] + r as f64, sum[1] + g as f64, sum[2] + b as f64);
        *n += 1.;
    }
    let mut bins: Vec<([u8; 3], [f32; 3], f32, Color)> = bins
        .into_iter()
        .map(|(key, (sum, n))| {
            let c = Color { r: (sum[0] / n / 255.) as f32, g: (sum[1] / n / 255.) as f32, b: (sum[2] / n / 255.) as f32, a: 1. };
            (key, oklab(c), n as f32, c)
        })
        .collect();
    bins.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    let far = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
    let mut chosen: Vec<usize> = Vec::new();
    while chosen.len() < count.min(bins.len()) {
        // Common colours win, but only when they differ from those that were taken.
        let score = |i: usize| {
            let apart = chosen.iter().map(|c| far(bins[i].1, bins[*c].1)).fold(f32::MAX, f32::min);
            if chosen.is_empty() {
                bins[i].2
            } else if apart < 0.05 {
                0.
            } else {
                bins[i].2.sqrt() * apart.min(0.4)
            }
        };
        let Some(best) = (0..bins.len()).max_by(|a, b| score(*a).total_cmp(&score(*b)).then(b.cmp(a))).filter(|i| score(*i) > 0.) else { break };
        chosen.push(best);
    }
    let near = |lab: [f32; 3]| (0..chosen.len()).min_by(|a, b| far(lab, bins[chosen[*a]].1).total_cmp(&far(lab, bins[chosen[*b]].1))).unwrap_or(0);
    let mut weight = vec![0.; chosen.len()];
    for bin in &bins {
        weight[near(bin.1)] += bin.2;
    }
    let mut out: Vec<(f32, Color)> = chosen.iter().zip(weight).map(|(i, w)| (w, bins[*i].3)).collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(out.into_iter().map(|(_, c)| Color::from_hex(&c.to_hex()).unwrap_or(c)).collect())
}

impl Editor {
    /// Adds colour variables to the collection "Colors", which it makes when there is none. Returns their ids.
    pub fn add_colors(&mut self, colors: &[(String, Color)]) -> EditResult<Vec<String>> {
        if colors.is_empty() {
            return Err(EditError::invalid("There are no colors to add."));
        }
        self.one_step(|e| {
            let found = e.doc.variable_collections.iter().find(|(_, c)| c.name == COLLECTION).map(|(id, _)| id.clone());
            let collection = match found {
                Some(id) => id,
                None => e.add_variable_collection(COLLECTION)?,
            };
            colors.iter().map(|(name, c)| e.add_variable(&collection, name, VariableKind::Color, Some(VariableValue::Color(*c)))).collect()
        })
    }

    /// The tints and shades of a colour as variables: "Brand/50" to "Brand/950".
    pub fn add_color_scale(&mut self, base: Color, name: &str) -> EditResult<Vec<String>> {
        let name = name.trim().trim_matches('/');
        if name.is_empty() {
            return Err(EditError::invalid("Give it a name."));
        }
        // A name that is taken gets a number for the whole scale.
        let taken = |name: &str| self.doc.variables.values().any(|v| v.name.starts_with(&format!("{name}/")));
        let free = (1..).map(|i| if i == 1 { name.to_string() } else { format!("{name} {i}") }).find(|n| !taken(n)).unwrap_or_default();
        let colors: Vec<(String, Color)> = scale(base).iter().map(|(step, c)| (format!("{free}/{step}"), *c)).collect();
        self.add_colors(&colors)
    }

    /// How well a text in one plain colour can be read. `None` for other layers, and over pictures.
    pub fn legible(&self, id: NodeId) -> Option<Legible> {
        let n = self.doc.get(id)?;
        let NodeKind::Text(t) = &n.kind else { return None };
        let paint = t.style.fills.iter().rev().find(|p| p.visible)?;
        let PaintKind::Solid(c) = paint.kind else { return None };
        let front = c.with_alpha(c.a * paint.opacity * n.opacity);
        let back = self.color_behind(id)?;
        let large = t.style.font_size >= 24. || (t.style.font_size >= 18.66 && t.style.font_weight >= 700);
        Some(Legible { front, back, ratio: contrast(front, back), large })
    }

    /// Makes texts that are too faint darker or lighter until they reach the contrast, or level AA of WCAG
    /// without one. Returns those that changed.
    pub fn make_legible(&mut self, ids: &[NodeId], least: Option<f32>) -> EditResult<Vec<NodeId>> {
        check_layers(&self.doc, ids)?;
        if least.is_some_and(|l| !(1. ..=21.).contains(&l)) {
            return Err(EditError::invalid("The contrast has to be between 1 and 21."));
        }
        let mut better = Vec::new();
        for id in ids {
            let Some(now) = self.legible(*id) else { continue };
            let least = least.unwrap_or(now.needs());
            if now.ratio >= least {
                continue;
            }
            let to = readable(over(now.front, now.back), now.back, least)
                .ok_or_else(|| EditError::invalid(format!("No color reaches a contrast of {least} on #{}.", now.back.to_hex())))?;
            better.push((*id, to));
        }
        self.one_step(|e| {
            for (id, to) in &better {
                e.edit_nodes(&[*id], |n| {
                    n.opacity = 1.;
                    if let NodeKind::Text(t) = &mut n.kind {
                        t.style.fills = vec![vds_doc::Paint::solid(*to)];
                        t.runs.iter_mut().for_each(|r| r.style.fills = t.style.fills.clone());
                    }
                })?;
            }
            Ok(better.iter().map(|(id, _)| *id).collect())
        })
    }

    /// The plain colour that is seen behind the middle of a layer, or `None` over a picture or a gradient.
    pub fn color_behind(&self, id: NodeId) -> Option<Color> {
        let doc = &self.doc;
        let b = crate::editor::node_bounds(doc, id)?;
        let mid = Vec2::new(b.x + b.w / 2., b.y + b.h / 2.);
        let holds = |n: &Node| {
            !matches!(n.kind, NodeKind::Text(_) | NodeKind::Line)
                && crate::editor::node_bounds(doc, n.id).is_some_and(|b| mid.x >= b.x && mid.y >= b.y && mid.x <= b.x + b.w && mid.y <= b.y + b.h)
        };
        // From the closest layer behind it to the page.
        let mut behind: Vec<&Node> = Vec::new();
        let mut child = id;
        while let Some(parent) = doc.get(child).and_then(|n| n.parent).and_then(|p| doc.get(p)) {
            let at = parent.children.iter().position(|c| *c == child)?;
            behind.extend(parent.children[..at].iter().rev().filter_map(|c| doc.get(*c)).filter(|n| n.visible && holds(n)));
            behind.push(parent);
            child = parent.id;
        }
        let mut glazes: Vec<Color> = Vec::new();
        for n in behind {
            if let NodeKind::Page { background } = n.kind {
                glazes.push(background.with_alpha(1.));
            }
            for p in n.fills.iter().rev().filter(|p| p.visible) {
                let PaintKind::Solid(c) = p.kind else { return None };
                glazes.push(c.with_alpha(c.a * p.opacity * n.opacity));
                if glazes.last().is_some_and(|c| c.a >= 0.999) {
                    break;
                }
            }
            if glazes.last().is_some_and(|c| c.a >= 0.999) {
                let last = glazes.pop()?;
                return Some(glazes.iter().rev().fold(last.with_alpha(1.), |below, top| over(*top, below)));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::Paint;

    fn hex(s: &str) -> Color {
        Color::from_hex(s).unwrap()
    }

    #[test]
    fn oklch_goes_there_and_back() {
        for s in ["000000", "FFFFFF", "FF0000", "00FF00", "0000FF", "3366FF", "808080", "C0FFEE"] {
            assert_eq!(from_oklch(to_oklch(hex(s))).to_hex(), s);
        }
        let vivid = from_oklch(Oklch { l: 0.7, c: 0.9, h: 1. });
        assert!((to_oklch(vivid).l - 0.7).abs() < 0.02 && (to_oklch(vivid).h - 1.).abs() < 0.05);
    }

    #[test]
    fn colors_have_plain_names() {
        for (s, name) in [("EF4444", "Red"), ("F97316", "Orange"), ("FACC15", "Yellow"), ("22C55E", "Green"), ("14B8A6", "Teal")] {
            assert_eq!(hue_name(hex(s)), name);
        }
        for (s, name) in [("3366FF", "Blue"), ("8B5CF6", "Purple"), ("EC4899", "Pink"), ("888888", "Gray")] {
            assert_eq!(hue_name(hex(s)), name);
        }
    }

    #[test]
    fn contrast_is_that_of_wcag() {
        assert!((contrast(Color::BLACK, Color::WHITE) - 21.).abs() < 0.01);
        assert!((contrast(hex("767676"), Color::WHITE) - 4.54).abs() < 0.01);
        assert!((contrast(Color::BLACK.with_alpha(0.), Color::WHITE) - 1.).abs() < 0.01);
    }

    #[test]
    fn readable_changes_as_little_as_it_can() {
        let c = readable(hex("8FA8FF"), Color::WHITE, 4.5).unwrap();
        let ratio = contrast(c, Color::WHITE);
        assert!((4.5..4.75).contains(&ratio), "{ratio}");
        assert!((to_oklch(c).h - to_oklch(hex("8FA8FF")).h).abs() < 0.06);
        assert_eq!(readable(Color::BLACK, Color::WHITE, 7.).unwrap(), Color::BLACK);
        assert!(contrast(readable(hex("555555"), hex("111111"), 4.5).unwrap(), hex("111111")) >= 4.5);
        assert!(readable(hex("777777"), hex("777777"), 7.).is_none());
    }

    #[test]
    fn a_scale_holds_its_color_and_goes_from_light_to_dark() {
        for base in ["3366FF", "FACC15", "111111", "FFFFFF", "16A34A"] {
            let all = scale(hex(base));
            assert!(all.iter().any(|(_, c)| c.to_hex() == base), "{base}");
            let light: Vec<f32> = all.iter().map(|(_, c)| to_oklch(*c).l).collect();
            assert!(light.windows(2).all(|w| w[0] > w[1] - 0.004), "{base} {light:?}");
        }
    }

    #[test]
    fn scales_become_variables_in_one_step() {
        let mut e = editor();
        let ids = one_step(&mut e, |e| e.add_color_scale(hex("3366FF"), " Brand ").unwrap());
        assert_eq!(ids.len(), 11);
        assert_eq!(e.doc.variables[&ids[0]].name, "Brand/50");
        let more = e.add_color_scale(hex("FF0000"), "Brand").unwrap();
        assert_eq!(e.doc.variables[&more[10]].name, "Brand 2/950");
        assert_eq!(e.variable_collections().len(), 1);
        refused(&mut e, |e| e.add_color_scale(hex("FF0000"), " / "));
    }

    #[test]
    fn a_picture_gives_its_main_colors() {
        let mut img = image::RgbaImage::from_pixel(64, 64, image::Rgba([250, 250, 250, 255]));
        for (x, y, p) in img.enumerate_pixels_mut() {
            if x < 20 {
                *p = image::Rgba([200, 30, 40, 255]);
            } else if y < 8 {
                *p = image::Rgba([20, 40, 200, 255]);
            }
        }
        let mut bytes = std::io::Cursor::new(Vec::new());
        img.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let found: Vec<String> = palette(bytes.get_ref(), 6).unwrap().iter().map(Color::to_hex).collect();
        assert_eq!(found, ["FAFAFA", "C81E28", "1428C8"]);
        assert!(palette(b"no picture", 6).is_err());
    }

    #[test]
    fn the_color_behind_a_text() {
        let mut e = editor();
        let page = e.page();
        let card = frame(&mut e, page, 0., 0., 200., 200.);
        let fill = |e: &mut Editor, id, c: Color| e.edit_nodes(&[id], |n| n.fills = vec![Paint::solid(c)]).unwrap();
        fill(&mut e, card, hex("3366FF"));
        let t = text(&mut e, card, "Hello");
        assert_eq!(e.color_behind(t).unwrap().to_hex(), "3366FF");
        fill(&mut e, card, Color::BLACK.with_alpha(0.5));
        let page_color = match e.page_node().kind {
            NodeKind::Page { background } => background,
            _ => unreachable!(),
        };
        assert_eq!(e.color_behind(t).unwrap(), over(Color::BLACK.with_alpha(0.5), page_color));
        let chip = rect(&mut e, card, 0., 0., 100., 100.);
        e.reorder(&[chip], ZMove::Back).unwrap();
        fill(&mut e, chip, hex("112233"));
        assert_eq!(e.color_behind(t).unwrap().to_hex(), "112233");
        e.edit_nodes(&[t], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.style.fills = vec![Paint::solid(hex("334455"))];
            }
        })
        .unwrap();
        assert!(e.legible(t).unwrap().ratio < 2.);
        assert_eq!(one_step(&mut e, |e| e.make_legible(&[t, chip], None).unwrap()), [t]);
        assert!(e.legible(t).unwrap().ratio >= 4.5);
        assert!(e.make_legible(&[t], None).unwrap().is_empty());
        assert!(e.legible(chip).is_none());
    }
}
