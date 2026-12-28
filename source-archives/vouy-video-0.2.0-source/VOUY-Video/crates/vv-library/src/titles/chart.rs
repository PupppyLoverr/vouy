//! A whole frame with one chart: heading, what is counted, legend, chart, source.
//!
//! The rows come as text that a person can change: `Spring | 34 | 28`. A first line such as `Season | Boats | Cars` or
//! `names: 2023 | 2024` names the series.

use super::fade_out;
use crate::kit::map;
use crate::stage::{GLIDE, Grow, SANS, Stage, Text, alpha, family, ink_on, is_color, text};
use vv_core::Param;

/// In this order, neighbours stay apart for people who see few colours. Checked on both papers.
const ON_DARK: [&str; 6] = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23"];
const ON_LIGHT: [&str; 6] = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17"];
pub(super) const COLOR: &str = ON_DARK[0];
pub(super) const SAMPLE: &str = "Year | Visitors\n2019 | 18200\n2020 | 6400\n2021 | 9800\n2022 | 15100\n2023 | 21700\n2024 | 24300";

#[derive(Debug, Default, PartialEq)]
pub(super) struct Rows {
    pub names: Vec<String>,
    pub labels: Vec<String>,
    pub values: Vec<Vec<f64>>,
    pub decimals: usize,
    /// Where each row stands in time, when the steps are uneven.
    pub at: String,
}

/// A number as a person may type it: 1200, 1,200, 1.5 or 1,5. With how many decimals it is written.
fn number(s: &str) -> Option<(f64, usize)> {
    let s = s.trim().replace('\u{2212}', "-");
    let body = s.strip_prefix('-').unwrap_or(&s);
    let groups: Vec<&str> = body.split('.').next()?.split(',').collect();
    let grouped = groups.len() > 1 && (1..=3).contains(&groups[0].len()) && groups[1..].iter().all(|g| g.len() == 3) && !(groups.len() == 2 && groups[0] == "0");
    let plain = if grouped { s.replace(',', "") } else { s.replace(',', ".") };
    let digits = plain.trim_start_matches('-');
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let v: f64 = plain.parse().ok().filter(|v: &f64| v.is_finite())?;
    Some((v, digits.split_once('.').map_or(0, |(_, d)| d.len())))
}

pub(super) fn rows(data: &str) -> Rows {
    let mut out = Rows::default();
    let mut wide = 0;
    for line in data.lines().filter(|l| !l.trim().is_empty()) {
        if let Some(at) = line.strip_prefix("at:") {
            out.at = at.trim().into();
            continue;
        }
        if let Some(names) = line.strip_prefix("names:").filter(|_| out.labels.is_empty()) {
            out.names = names.split('|').map(|c| c.trim().to_string()).collect();
            wide = out.names.len();
            continue;
        }
        let cells: Vec<&str> = line.split('|').collect();
        // Years above the columns are names and no figures.
        let year = |c: &&str| c.trim().len() == 4 && c.trim().parse::<u32>().is_ok_and(|y| (1500..2200).contains(&y));
        if out.labels.is_empty() && out.names.is_empty() && cells.len() > 2 && cells[1..].iter().all(year) {
            out.names = cells[1..].iter().map(|c| c.trim().to_string()).collect();
            continue;
        }
        // The numbers stand last, so a name may hold a bar.
        let n = cells.iter().rev().take_while(|c| number(c).is_some()).count().min(cells.len() - 1);
        if n == 0 {
            if out.labels.is_empty() && out.names.is_empty() {
                out.names = cells[1..].iter().map(|c| c.trim().to_string()).collect();
            }
            continue;
        }
        if wide == 0 {
            wide = if out.names.is_empty() { n } else { out.names.len().min(n) };
        }
        if n < wide {
            continue;
        }
        let from = cells.len() - wide;
        let read: Vec<(f64, usize)> = cells[from..].iter().filter_map(|c| number(c)).collect();
        out.decimals = read.iter().map(|r| r.1).fold(out.decimals, usize::max);
        out.values.push(read.into_iter().map(|r| r.0).collect());
        out.labels.push(cells[..from].join("|").trim().to_string());
    }
    out.names.resize(wide, String::new());
    // Three are enough to read, unless a small value would look like nothing.
    let least = out.values.iter().flatten().filter(|v| **v != 0.0).map(|v| v.abs()).fold(1.0, f64::min);
    out.decimals = out.decimals.min(3.max(2 - least.log10().floor() as i64) as usize);
    out
}

/// A short sign goes to the figures. A longer unit is a sentence of its own under the heading.
fn unit(s: &str) -> (String, String, String) {
    let s = s.trim();
    let money = |c: char| matches!(c, '$' | '€' | '£' | '¥' | '₹' | '₩' | '₺' | '₽' | '₿');
    if let Some(c) = s.chars().next().filter(|c| money(*c)) {
        let rest = &s[c.len_utf8()..];
        if rest.chars().count() <= 3 {
            return (c.into(), rest.trim().into(), String::new());
        }
    }
    let n = s.chars().count();
    if s.is_empty() || n > 5 {
        return (String::new(), String::new(), s.into());
    }
    let tight = s.starts_with(['%', '°', '‰', '×']);
    (String::new(), if tight { s.into() } else { format!("\u{a0}{s}") }, String::new())
}

pub(super) fn draw(s: &mut Stage) {
    let (u, len) = (s.u, s.len);
    let (w, h) = (s.w, s.h);
    let back = s.text("back");
    let light = back == "light" || is_color(&back) && ink_on(&back) != "#ffffff";
    let (paper, ink, quiet) = if light { ("#f7f6f3", "#16191f", "#a9adb4") } else { ("#11151c", "#f4f6f9", "#6d7683") };
    let paper = if is_color(&back) { back.clone() } else { paper.into() };
    let over = !matches!(back.as_str(), "dark" | "light" | "panel") && !is_color(&back);
    let data = rows(&s.text("data"));
    let m = data.names.len();

    let side = w * 0.075;
    let (x, wide) = (-w / 2.0 + side, w - side * 2.0);
    // The buttons of phone apps cover the foot of a tall film.
    let (top, foot) = if s.tall() { (-h * 0.36, h * 0.3) } else { (-h * 0.5 + h * 0.095, h * 0.5 - h * 0.08) };
    if back == "panel" {
        let pad = 44.0 * u;
        s.block("Panel", [0.0, (top + foot) / 2.0], [wide + pad * 2.0, foot - top + pad * 2.1], 22.0 * u, &alpha(&paper, 0.9), Grow::Fade, 0.0, 0.4);
    } else if !over {
        s.back("Paper", "solid", map! { color: paper.as_str() }, 0.35);
    }

    let font = s.text("font");
    let own = |t: Text| {
        let t = if over { t } else { t.plain() };
        let known = family(&font);
        Text { font: known.unwrap_or(SANS), ..t }.with(map! { font: font.as_str() })
    };
    let mut y = top;
    let (before, after, long) = unit(&s.text("unit"));
    let title = own(text(s.text("title"), SANS, 66.0).weight(700.0).left().color(ink).lead(1.12).within(wide, 2));
    if !title.text.trim().is_empty() {
        let f = title.fit(u);
        s.write(&title.at(x, y + f.h / 2.0).enter("mask_up", "line", 0.7, 0.05).leave("fade", 0.35));
        y += f.h + 34.0 * u;
    }
    let sub = [s.text("subtitle").trim().to_string(), long].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
    if !sub.is_empty() {
        let t = own(text(sub, SANS, 34.0).weight(500.0).left().color(alpha(ink, 0.72)).within(wide, 2));
        let f = t.fit(u);
        s.write(&t.at(x, y + f.h / 2.0).enter("fade", "all", 0.5, 0.25).leave("fade", 0.35));
        y += f.h + 34.0 * u;
    }
    let slots = if light { ON_LIGHT } else { ON_DARK };
    let first = s.color("color");
    let first = if first == COLOR { slots[0].to_string() } else { first };
    let mut colors = vec![first.clone()];
    colors.extend(slots.iter().skip(1).filter(|c| apart(c, &first)).map(|c| c.to_string()));
    if apart(slots[0], &first) {
        colors.push(slots[0].into());
    }
    let form = s.text("form");
    if m > 1 && form != "ring" {
        // One line for each row of the legend that the width asks for.
        let (mut cx, step) = (x, 48.0 * u);
        for (i, name) in data.names.iter().enumerate().take(colors.len()) {
            let t = own(text(name.as_str(), SANS, 30.0).weight(500.0).left().color(alpha(ink, 0.86)).within(wide - 40.0 * u, 1));
            let f = t.fit(u);
            let need = 36.0 * u + f.w;
            if cx > x && cx + need > x + wide {
                (cx, y) = (x, y + step);
            }
            let at = [cx + 11.0 * u, y + 13.0 * u];
            s.block("Key", at, [22.0 * u, 22.0 * u], 5.0 * u, &colors[i], Grow::Fade, 0.35, 0.4);
            s.write(&t.at(cx + 36.0 * u, at[1]).enter("fade", "all", 0.4, 0.35).leave("fade", 0.35));
            cx += need + 40.0 * u;
        }
        y += step + 6.0 * u;
    }
    let source = own(text(s.text("source"), SANS, 25.0).weight(500.0).left().color(alpha(ink, 0.66)).within(wide, 2));
    let mut bottom = foot;
    if !source.text.trim().is_empty() {
        let f = source.fit(u);
        bottom -= f.h + 40.0 * u;
        s.write(&source.at(x, foot - f.h / 2.0).enter("fade", "all", 0.5, 0.6).leave("fade", 0.35));
    }
    if data.values.is_empty() || bottom - y < 40.0 * u {
        return;
    }
    y += 14.0 * u;
    let mut high = bottom - y;
    // A few lying or standing bars would look lost on a very tall field.
    if s.tall() {
        high = high.min(wide * 1.15);
    }
    let mark = data.labels.iter().position(|l| !l.is_empty() && l.eq_ignore_ascii_case(s.text("highlight").trim()));
    let size = if s.tall() { 32.0 } else { 30.0 } * u;
    let mut spec = format!("table\nbefore: {before}\nafter: {after}\ndecimals: {}\ntext: {size:.2}\nfont: {font}\ncolors: {}\nquiet: {quiet}\nsurface: {}\n", data.decimals, colors.join(" "), if over { "#00000000" } else { &paper });
    if let Some(i) = mark {
        spec += &format!("highlight: {i}\n");
    }
    if form == "line" {
        spec += &format!("from: {}\n", floor(&data.values));
        if !data.at.is_empty() {
            spec += &format!("at: {}\n", data.at);
        }
    }
    if form == "ring" && !after.starts_with('%') {
        spec += "total: Total\n";
    }
    for r in &data.values {
        spec += &format!("row: {}\n", r.iter().map(f64::to_string).collect::<Vec<_>>().join(" "));
    }
    let style = match form.as_str() {
        "ring" => "ring",
        "line" if m == 1 => "area",
        "line" => "line",
        _ => "bars",
    };
    let mut p = map! { style: style, values: spec, labels: data.labels.join("\n"), color: first, text_color: ink, size: [wide, high], gap: 0.36 };
    let run: Param = s.run(0.0, 1.0, 0.3, 1.5, GLIDE);
    p.insert("progress".into(), run);
    let at = fade_out(s, map! { position: [0.0, y + high / 2.0] }, len, 0.35);
    s.add("Chart", "chart", p, at, 0, len);
}

/// Where the scale of a line begins. Zero, unless all values lie so close together that the line would be flat: then the
/// figures on the scale show where it begins.
fn floor(values: &[Vec<f64>]) -> f64 {
    let all = || values.iter().flatten().copied();
    let (lo, hi) = (all().fold(f64::MAX, f64::min), all().fold(f64::MIN, f64::max));
    if lo > 0.0 && hi > lo && hi - lo < lo * 0.25 { lo } else { 0.0 }
}

fn apart(a: &str, b: &str) -> bool {
    let c = |s: &str| vv_core::value::parse_color(s).unwrap_or([1.0; 4]);
    let (a, b) = (c(a), c(b));
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt() > 0.28
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_read_as_a_person_types_them() {
        let r = rows("Place | Boats | Cars\nBergen, Norway | 1,200 | 1.5\nA | B | -3 | 2,25\n\nTurku | x | 4");
        assert_eq!(r.names, ["Boats", "Cars"]);
        assert_eq!(r.labels, ["Bergen, Norway", "A | B"]);
        assert_eq!(r.values, [[1200.0, 1.5], [-3.0, 2.25]]);
        assert_eq!(r.decimals, 2);
        assert_eq!(rows("Another value"), Rows::default());
        assert_eq!(rows("at: 0 31\nJan | 1\nFeb | 2").at, "0 31");
        assert_eq!(rows("0,125 | 0,125").values, [[0.125]]);
        for head in ["names: 2023 | 2024", "Month | 2023 | 2024"] {
            let r = rows(&format!("{head}\nJan | 12 | 14"));
            assert_eq!((r.names, r.labels, r.values), (vec!["2023".to_string(), "2024".into()], vec!["Jan".to_string()], vec![vec![12.0, 14.0]]), "{head}");
        }
        assert_eq!(rows("names: 2024\nJan | 12").names, ["2024"]);
        assert_eq!((rows("a | 3.14159").decimals, rows("a | 0.00042").decimals), (3, 5));
    }

    #[test]
    fn units_go_where_they_are_read() {
        assert_eq!(unit("$"), ("$".into(), "".into(), "".into()));
        assert_eq!(unit("$m"), ("$".into(), "m".into(), "".into()));
        assert_eq!(unit("%"), ("".into(), "%".into(), "".into()));
        assert_eq!(unit("km/h"), ("".into(), "\u{a0}km/h".into(), "".into()));
        assert_eq!(unit("thousand tonnes").2, "thousand tonnes");
    }

    #[test]
    fn a_line_begins_at_zero_unless_it_would_be_flat() {
        assert_eq!(floor(&[vec![5.0], vec![90.0]]), 0.0);
        assert_eq!(floor(&[vec![98.0], vec![102.0]]), 98.0);
        assert_eq!(floor(&[vec![-1.0], vec![0.5]]), 0.0);
    }
}
