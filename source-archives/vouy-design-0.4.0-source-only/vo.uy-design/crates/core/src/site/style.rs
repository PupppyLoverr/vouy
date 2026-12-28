//! The style sheet: equal styles share one class, and narrow screens get only what differs.

use std::collections::{HashMap, HashSet};

use vds_doc::{Document, NodeId};

use crate::ops::{OnSite, site_motion_css};

/// Properties with their values, in the order they are written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decls(pub Vec<(String, String)>);

impl Decls {
    pub fn set(&mut self, property: &str, value: impl Into<String>) {
        let value = value.into();
        match self.0.iter_mut().find(|d| d.0 == property) {
            Some(d) => d.1 = value,
            None => self.0.push((property.into(), value)),
        }
    }

    pub fn get(&self, property: &str) -> Option<&str> {
        self.0.iter().find(|d| d.0 == property).map(|d| d.1.as_str())
    }

    pub fn drop(&mut self, property: &str) {
        self.0.retain(|d| d.0 != property);
    }

    pub fn with(mut self, more: &Decls) -> Self {
        more.0.iter().for_each(|(p, v)| self.set(p, v.clone()));
        self
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What has to be said so that something that looks like `from` looks like `self`.
    pub fn over(&self, from: &Decls) -> Decls {
        let mut out = Decls(self.0.iter().filter(|(p, v)| from.get(p) != Some(v)).cloned().collect());
        for (p, _) in from.0.iter().filter(|(p, _)| self.get(p).is_none()) {
            out.0.push((p.clone(), if p == "display" { "block" } else { "unset" }.into()));
        }
        out
    }

    /// Lengths as shares of the width of the box around, for what grows and shrinks as a whole.
    pub fn scaled(&mut self, width: f32) {
        for (_, v) in &mut self.0 {
            *v = scale(v, width);
        }
    }
}

/// The length of what is no number at the start of a value: a name, a string, the address of a file.
fn fixed_part(v: &str) -> usize {
    let after = |open: &str, close: char| v.strip_prefix(open).map(|r| r.find(close).map_or(v.len(), |i| open.len() + i + 1));
    after("url(\"", '"').or_else(|| after("url(", ')')).or_else(|| after("var(", ')')).or_else(|| after("\"", '"')).unwrap_or(0)
}

/// `12px` in a box of 1200 becomes `1cqw`. Names of files and variables stay.
fn scale(v: &str, width: f32) -> String {
    let mut out = String::new();
    let mut rest = v;
    while let Some(at) = ["url(", "var(", "\""].iter().filter_map(|s| rest.find(s)).min() {
        out.push_str(&scale_numbers(&rest[..at], width));
        let end = at + fixed_part(&rest[at..]);
        out.push_str(&rest[at..end]);
        rest = &rest[end..];
    }
    out + &scale_numbers(rest, width)
}

fn scale_numbers(v: &str, width: f32) -> String {
    let mut out = String::new();
    let mut rest = v;
    while let Some(at) = rest.find("px") {
        let start =
            rest[..at].rfind(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).map_or(0, |i| i + rest[i..].chars().next().map_or(1, char::len_utf8));
        let in_name = rest[..start].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        match rest[start..at].parse::<f32>() {
            Ok(x) if width > 0. && !in_name => out.push_str(&format!("{}{}cqw", &rest[..start], short(x / width * 100., 4))),
            _ => out.push_str(&rest[..at + 2]),
        }
        rest = &rest[at + 2..];
    }
    out + rest
}

/// A number with at most `places` digits after the point.
pub fn short(v: f32, places: usize) -> String {
    let v = if v.is_finite() { v } else { 0. };
    let s = format!("{v:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.into() }
}

pub fn px(v: f32) -> String {
    format!("{}px", short(v, 2))
}

/// A layer whose keyframes play, and the width of the box that it grows and shrinks with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    pub id: NodeId,
    pub scaled: Option<f32>,
}

/// The look of one kind of element.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub base: Decls,
    pub tablet: Decls,
    pub phone: Decls,
    /// Declarations for states, such as `:hover` or `:hover .label`.
    pub states: Vec<(String, Decls)>,
    /// Those only for people who do not mind movement.
    pub motion: Vec<(String, Decls)>,
    /// Those only where the browser ties animations to scrolling.
    pub scroll: Decls,
    /// Whose keyframes play here at the drawn width, on tablets and on phones. Such a class is not shared.
    pub plays: [Option<Play>; 3],
    /// More classes for the element.
    pub kind: &'static str,
}

impl Look {
    fn key(&self) -> String {
        format!("{self:?}")
    }

    /// The keyframes for one of the three widths, as CSS for the class `class`.
    fn keyframes(&self, doc: &Document, class: &str, at: usize) -> Option<String> {
        let play = self.plays[at]?;
        // No class has an underscore, so the names are free.
        let name = format!("{class}{}", ["", "_tablet", "_phone"][at]);
        let sized = ["width", "height"].map(|p| {
            let value = [&self.phone, &self.tablet, &self.base][2 - at..].iter().find_map(|d| d.get(p));
            value.is_some_and(|v| !matches!(v, "auto" | "unset" | "max-content"))
        });
        let css = site_motion_css(doc, play.id, class, &OnSite { name: &name, sized })?;
        // The rules are written inside a query for motion already.
        let css = css.split("@media (prefers-reduced-motion").next().unwrap_or_default();
        Some(play.scaled.map_or_else(|| css.to_string(), |w| scale(css, w)))
    }
}

#[derive(Default)]
pub struct Sheet {
    classes: Vec<(String, Look)>,
    known: HashMap<String, usize>,
    names: HashSet<String>,
}

impl Sheet {
    /// The class for a look, named after the first layer that has it.
    pub fn class(&mut self, name: &str, look: Look) -> String {
        let key = look.key();
        if let Some(at) = self.known.get(&key) {
            return self.classes[*at].0.clone();
        }
        let base = match super::plan::kebab(name) {
            s if s.is_empty() => "layer".into(),
            s if s.starts_with(|c: char| c.is_ascii_digit()) => format!("layer-{s}"),
            s => s.split('-').take(4).collect::<Vec<_>>().join("-"),
        };
        let mut free = base.clone();
        let mut at = 2;
        while !self.names.insert(free.clone()) {
            free = format!("{base}-{at}");
            at += 1;
        }
        self.known.insert(key, self.classes.len());
        self.classes.push((free.clone(), look));
        free
    }

    /// Keeps a name that the page itself uses.
    pub fn reserve(&mut self, name: &str) {
        self.names.insert(name.into());
    }

    pub fn write(&self, doc: &Document, tablet: u16, phone: u16) -> String {
        let mut out = String::new();
        let rule = |out: &mut String, selector: &str, d: &Decls, indent: &str| {
            if !d.is_empty() {
                out.push_str(&format!("{indent}{selector} {{\n"));
                d.0.iter().for_each(|(p, v)| out.push_str(&format!("{indent}  {p}: {v};\n")));
                out.push_str(&format!("{indent}}}\n"));
            }
        };
        for (name, look) in &self.classes {
            rule(&mut out, &format!(".{name}"), &look.base, "");
            for (state, d) in &look.states {
                rule(&mut out, &format!(".{name}{state}"), d, "");
            }
        }
        for (width, pick) in [(tablet, (|l: &Look| l.tablet.clone()) as fn(&Look) -> Decls), (phone, |l| l.phone.clone())] {
            let mut body = String::new();
            self.classes.iter().for_each(|(name, look)| rule(&mut body, &format!(".{name}"), &pick(look), "  "));
            if self.classes.iter().any(|(_, l)| if width == tablet { l.kind.contains("tablet") } else { !l.kind.is_empty() }) {
                body.push_str(&MENU.replace("$SCOPE", if width == tablet { ".menu-tablet" } else { "" }));
            }
            if !body.is_empty() {
                out.push_str(&format!("\n@media (max-width: {width}px) {{\n{body}}}\n"));
            }
        }
        let mut body = String::new();
        for (name, look) in &self.classes {
            for (state, d) in &look.motion {
                rule(&mut body, &format!(".{name}{state}"), d, "  ");
            }
            if let Some(css) = look.keyframes(doc, name, 0) {
                css.trim_end().lines().for_each(|l| body.push_str(&format!("  {l}\n")));
            }
        }
        let mut scroll = String::new();
        self.classes.iter().for_each(|(name, look)| rule(&mut scroll, &format!(".{name}"), &look.scroll, "    "));
        if !scroll.is_empty() {
            body.push_str(&format!("  @supports (animation-timeline: view()) {{\n{scroll}  }}\n"));
        }
        for (v, width) in [(1, tablet), (2, phone)] {
            let mut narrow = String::new();
            for (name, look) in self.classes.iter().filter(|c| c.1.plays[v] != c.1.plays[v - 1]) {
                let css = look.keyframes(doc, name, v).unwrap_or_else(|| format!(".{name} {{\n  animation: none;\n}}\n"));
                css.trim_end().lines().for_each(|l| narrow.push_str(&format!("    {l}\n")));
            }
            if !narrow.is_empty() {
                body.push_str(&format!("  @media (max-width: {width}px) {{\n{narrow}  }}\n"));
            }
        }
        if !body.is_empty() {
            out.push_str(&format!("\n@media (prefers-reduced-motion: no-preference) {{\n{body}}}\n"));
        }
        for (name, frames) in KEYFRAMES {
            if out.contains(&format!("animation: {name} ")) {
                out.push_str(&format!("\n@keyframes {name} {{\n{frames}}}\n"));
            }
        }
        out
    }
}

/// An open menu, and its button in place of the links.
const MENU: &str = "  .menu-button$SCOPE {
    display: inline-flex;
  }
  .menu$SCOPE:not(:popover-open) {
    display: none;
  }
  .menu$SCOPE:popover-open {
    position: fixed;
    inset: 72px 16px auto;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 20px;
    padding: 24px;
    border-radius: 16px;
    background: var(--menu-fill, Canvas);
    box-shadow: 0 16px 48px rgba(0, 0, 0, 0.24);
  }
";

const KEYFRAMES: [(&str, &str); 12] = [
    ("reveal-drop", "  from { opacity: 0; translate: 0 -48px; }\n"),
    ("reveal-slide-left", "  from { opacity: 0; translate: 48px 0; }\n"),
    ("reveal-shrink", "  from { opacity: 0; scale: 1.1; }\n"),
    ("reveal-wipe", "  from { clip-path: inset(-50% 150% -50% -50%); }\n  to { clip-path: inset(-50%); }\n"),
    ("reveal-flip", "  from { opacity: 0; rotate: x 40deg; }\n"),
    ("reveal-fade", "  from { opacity: 0; }\n"),
    ("reveal-rise", "  from { opacity: 0; translate: 0 48px; }\n"),
    ("reveal-scale", "  from { opacity: 0; scale: 0.92; }\n"),
    ("reveal-slide", "  from { opacity: 0; translate: -48px 0; }\n"),
    ("reveal-blur", "  from { opacity: 0; filter: blur(16px); }\n"),
    ("marquee", "  to { translate: calc(-50% - var(--marquee-gap, 0px) / 2) 0; }\n"),
    ("parallax", "  from { translate: 0 var(--parallax); }\n  to { translate: 0 calc(-1 * var(--parallax)); }\n"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_scale_with_the_box() {
        assert_eq!(scale("0px 4px 12px 0px rgba(0, 0, 0, 0.5)", 1200.), "0cqw 0.3333cqw 1cqw 0cqw rgba(0, 0, 0, 0.5)");
        assert_eq!(scale("calc(50% + -12px)", 1200.), "calc(50% + -1cqw)");
        assert_eq!(scale("auto", 1200.), "auto");
        for name in ["url(\"assets/hero-1200px.png\")", "url(\"assets/16px.png\")", "var(--radius-16px)", "hero-1200px-move"] {
            assert_eq!(scale(&format!("{name} 12px"), 1200.), format!("{name} 1cqw"));
        }
    }

    #[test]
    fn equal_looks_share_a_class_and_only_differences_are_repeated() {
        let mut a = Decls::default();
        a.set("display", "flex");
        a.set("gap", "8px");
        let mut b = Decls::default();
        b.set("gap", "4px");
        assert_eq!(b.over(&a).0, [("gap".to_string(), "4px".to_string()), ("display".into(), "block".into())]);
        let mut s = Sheet::default();
        let look = Look { base: a, phone: b, ..Default::default() };
        assert_eq!(s.class("Card / Big", look.clone()), "card-big");
        assert_eq!(s.class("Other", look), "card-big");
        assert_eq!(s.class("Card big", Look::default()), "card-big-2");
        let css = s.write(&Document::new("t"), 900, 640);
        assert!(css.contains(".card-big {\n  display: flex;\n  gap: 8px;\n}") && css.contains("@media (max-width: 640px)"), "{css}");
    }
}
