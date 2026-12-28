//! XML pre-scan: usvg turns `<rect>`, `<circle>` and `<ellipse>` into plain
//! paths. To rebuild Rectangle / Ellipse nodes we find those elements first,
//! make sure each carries an `id` (usvg keeps ids on its paths) and remember
//! what shape the id stood for.

use crate::SvgError;
use std::collections::HashMap;

/// Prefix of ids we inject; never shown as layer names.
pub const GENERATED_ID: &str = "__dsg";
/// Injected on an unnamed `<g>` with several element children so usvg keeps it and the
/// converter does not fold it: in hand-written SVG such a group is an artboard or a
/// section, not a wrapper. Starts with [`GENERATED_ID`], so it is never shown as a name.
pub const KEPT_GROUP_ID: &str = "__dsgg";

/// Most elements an SVG may stand for.
const MAX_WRITTEN_OUT: u64 = 200_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// `rx`, `ry` as written (already defaulted from each other), `None` when
    /// the value uses units we do not evaluate (then the rect stays a vector).
    Rect {
        rx: Option<f32>,
        ry: Option<f32>,
    },
    Ellipse,
}

pub struct Scanned {
    /// The markup to feed to usvg (ids injected).
    pub svg: String,
    pub shapes: HashMap<String, Shape>,
}

pub fn prescan(svg: &str) -> Result<Scanned, SvgError> {
    let Ok(doc) = roxmltree::Document::parse_with_options(svg, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }) else {
        // usvg will report the parse error.
        return Ok(Scanned { svg: svg.to_string(), shapes: HashMap::new() });
    };
    if written_out(&doc) > MAX_WRITTEN_OUT {
        return Err(SvgError::TooMuch);
    }
    let mut shapes = HashMap::new();
    let mut inserts: Vec<(usize, String)> = Vec::new();
    let mut counter = 0usize;
    for node in doc.descendants().filter(|n| n.is_element()) {
        let shape = match node.tag_name().name() {
            "rect" => {
                let rx = len_attr(&node, "rx");
                let ry = len_attr(&node, "ry");
                // An unparsable value poisons both radii.
                let bad = matches!(rx, Some(None)) || matches!(ry, Some(None));
                let (rx, ry) = if bad {
                    (None, None)
                } else {
                    let (rx, ry) = (rx.flatten(), ry.flatten());
                    (Some(rx.or(ry).unwrap_or(0.0)), Some(ry.or(rx).unwrap_or(0.0)))
                };
                Shape::Rect { rx, ry }
            }
            "circle" | "ellipse" => Shape::Ellipse,
            "g" => {
                let unnamed = node.attribute("id").is_none_or(str::is_empty) && node.attribute("data-name").is_none();
                if unnamed && node.children().filter(|c| c.is_element()).count() >= 2 {
                    let id = format!("{KEPT_GROUP_ID}{counter}");
                    counter += 1;
                    let start = node.range().start;
                    inserts.push((start + 2, format!(" id=\"{id}\"")));
                }
                continue;
            }
            _ => continue,
        };
        let id = match node.attribute("id") {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => {
                let id = format!("{GENERATED_ID}{counter}");
                counter += 1;
                // Insert right after the tag name.
                let start = node.range().start;
                let rest = &svg[start + 1..];
                let name_len = rest.find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(rest.len());
                inserts.push((start + 1 + name_len, format!(" id=\"{id}\"")));
                id
            }
        };
        shapes.insert(id, shape);
    }
    if inserts.is_empty() {
        return Ok(Scanned { svg: svg.to_string(), shapes });
    }
    inserts.sort_by_key(|(at, _)| *at);
    let mut out = String::with_capacity(svg.len() + inserts.iter().map(|(_, text)| text.len()).sum::<usize>());
    let mut done = 0;
    for (at, text) in inserts {
        out.push_str(&svg[done..at]);
        out.push_str(&text);
        done = at;
    }
    out.push_str(&svg[done..]);
    Ok(Scanned { svg: out, shapes })
}

/// How many elements there are once every `use`, mask, clip, pattern and filter is written out
/// where it is used. usvg copies them, so a few nested ones can fill the memory.
fn written_out(doc: &roxmltree::Document) -> u64 {
    let all: Vec<roxmltree::Node> = doc.descendants().filter(|n| n.is_element()).collect();
    let place: HashMap<roxmltree::NodeId, usize> = all.iter().enumerate().map(|(i, n)| (n.id(), i)).collect();
    let ids: HashMap<&str, usize> = all.iter().enumerate().filter_map(|(i, n)| Some((n.attribute("id")?, i))).collect();
    let mut styled: HashMap<String, Vec<usize>> = HashMap::new();
    for css in all.iter().filter(|n| n.tag_name().name() == "style").filter_map(|n| n.text()) {
        for rule in css.split('}') {
            let Some((selectors, body)) = rule.split_once('{') else { continue };
            let to: Vec<usize> = links(body).filter_map(|id| ids.get(id).copied()).collect();
            if to.is_empty() {
                continue;
            }
            for last in selectors.split(',').filter_map(|s| s.split_whitespace().next_back()) {
                let key = last.split([':', '[']).next().unwrap_or(last);
                let key = key.rfind(['.', '#']).map_or(key, |at| &key[at..]);
                styled.entry(if key.is_empty() { "*" } else { key }.to_string()).or_default().extend(&to);
            }
        }
    }
    let used = |n: &roxmltree::Node| {
        let mut to: Vec<usize> = n.children().filter(|c| c.is_element()).map(|c| place[&c.id()]).collect();
        for a in n.attributes() {
            to.extend(links(a.value()).filter_map(|id| ids.get(id).copied()));
            if a.name() == "href" {
                to.extend(a.value().trim().strip_prefix('#').and_then(|id| ids.get(id).copied()));
            }
        }
        if !styled.is_empty() {
            let mut keys = vec!["*".to_string(), n.tag_name().name().to_string()];
            keys.extend(n.attribute("id").map(|id| format!("#{id}")));
            keys.extend(n.attribute("class").unwrap_or_default().split_whitespace().map(|c| format!(".{c}")));
            to.extend(keys.iter().filter_map(|k| styled.get(k)).flatten());
        }
        // Colours are kept once.
        to.retain(|i| !matches!(all[*i].tag_name().name(), "linearGradient" | "radialGradient"));
        to
    };
    let mut count: Vec<Option<u64>> = vec![None; all.len()];
    let mut open = vec![false; all.len()];
    let mut most = 0;
    for start in 0..all.len() {
        if count[start].is_some() {
            continue;
        }
        open[start] = true;
        let mut stack = vec![(start, used(&all[start]), 1_u64)];
        while let Some((at, to, sum)) = stack.last_mut() {
            match to.pop() {
                Some(next) if open[next] => {}
                Some(next) => match count[next] {
                    Some(n) => *sum = sum.saturating_add(n),
                    None => {
                        open[next] = true;
                        stack.push((next, used(&all[next]), 1));
                    }
                },
                None => {
                    let (at, sum) = (*at, *sum);
                    (count[at], open[at]) = (Some(sum), false);
                    most = most.max(sum);
                    stack.pop();
                    if let Some((_, _, above)) = stack.last_mut() {
                        *above = above.saturating_add(sum);
                    }
                }
            }
        }
    }
    most
}

/// The ids in every `url(#id)` of a value.
fn links(value: &str) -> impl Iterator<Item = &str> {
    value.split("url(").skip(1).filter_map(|v| {
        let id = v.split(')').next()?.trim().trim_matches(['"', '\'']).trim();
        id.strip_prefix('#')
    })
}

/// `Some(Some(v))` parsed, `Some(None)` present but not a plain length, `None` absent.
fn len_attr(node: &roxmltree::Node, name: &str) -> Option<Option<f32>> {
    let v = node.attribute(name)?.trim();
    let num = v.strip_suffix("px").unwrap_or(v).trim();
    Some(num.parse::<f32>().ok().filter(|n| n.is_finite() && *n >= 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injects_ids_and_records_shapes() {
        let s = prescan(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><rect id="a" width="4" height="4" ry="2"/><circle r="3"/><ellipse id="e" rx="1" ry="2"/><rect width="1" height="1" rx="50%"/></svg>"#,
        )
        .unwrap();
        assert_eq!(s.shapes["a"], Shape::Rect { rx: Some(2.0), ry: Some(2.0) });
        assert_eq!(s.shapes["e"], Shape::Ellipse);
        assert_eq!(s.shapes.len(), 4);
        assert!(s.svg.contains("<circle id=\"__dsg0\" r=\"3\"/>"));
        assert!(s.svg.contains("<rect id=\"__dsg1\" width=\"1\""));
        assert!(s.shapes.values().any(|v| *v == Shape::Rect { rx: None, ry: None }));
    }

    #[test]
    fn copies_of_copies_are_counted_before_they_are_made() {
        let count = |svg: &str| written_out(&roxmltree::Document::parse(svg).unwrap());
        assert_eq!(count(r##"<svg><g id="a"><path/><path/></g><use href="#a"/><use href="#a"/></svg>"##), 12);
        assert_eq!(count(r##"<svg><style>.m, g .n{mask:url( '#m' )} rect{fill:red}</style><mask id="m"><rect/></mask><path class="k m"/><path class="n"/><path/></svg>"##), 11);
        assert_eq!(count(r##"<svg><g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g></svg>"##), 7);
        let mut svg = String::from(r#"<svg><mask id="m0"><rect/></mask>"#);
        for i in 1..80 {
            svg.push_str(&format!(r##"<mask id="m{i}" mask="url(#m{0})"><rect style="mask:url(#m{0})"/></mask>"##, i - 1));
        }
        assert_eq!(count(&(svg + "</svg>")), u64::MAX);
    }
}
