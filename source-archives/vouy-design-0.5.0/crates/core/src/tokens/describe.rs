//! DESIGN.md: the design system in plain words and tables, for people and coding agents.

use std::collections::HashSet;
use std::fmt::Write;

use vds_doc::{Document, Effect, LineHeight, NodeKind, PropKind, PropValue, Style, Variable, VariableCollection, VariableKind, VariableValue, variant_set};
use vds_export::css_color;

use super::{brief, property};
use crate::ops::collections;

const MAX_COMPONENTS: usize = 500;

/// Text for a cell of a table or a heading. Nothing in it can end the cell or begin markup.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in brief(text).chars() {
        if matches!(c, '|' | '`' | '*' | '_' | '<' | '>' | '[' | ']' | '\\' | '#') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn num(x: f32) -> String {
    let x = (f64::from(x) * 100.).round() / 100.;
    format!("{}", if x == 0. { 0. } else { x })
}

fn table(out: &mut String, head: &[String], rows: &[Vec<String>]) {
    let _ = writeln!(out, "| {} |", head.join(" | "));
    let _ = writeln!(out, "|{}", " --- |".repeat(head.len()));
    for row in rows {
        let _ = writeln!(out, "| {} |", row.join(" | "));
    }
    out.push('\n');
}

pub fn export(doc: &Document) -> String {
    let mut out = format!("# {}\n\n", plain(if doc.name.trim().is_empty() { "Design system" } else { &doc.name }));
    out.push_str("The design system of this project. Use these names and values in code. Do not write a value by hand when a variable has it.\n\n");
    let all = collections(doc);
    if !all.is_empty() {
        out.push_str("The column CSS has the name of the custom property. The formats css and tailwind of the same export define them.\n\n");
    }
    let modes: Vec<&&VariableCollection> = all.iter().filter(|c| c.modes.len() > 1).collect();
    if !modes.is_empty() {
        out.push_str("## Modes\n\n");
        for c in &modes {
            let names: Vec<String> =
                c.modes.iter().map(|m| if m.id == c.default_mode { format!("{} (default)", plain(&m.name)) } else { plain(&m.name) }).collect();
            let _ = writeln!(out, "- {}: {}", plain(&c.name), names.join(", "));
        }
        out.push('\n');
    }
    for (kind, title) in
        [(VariableKind::Color, "Colors"), (VariableKind::Number, "Sizes and spacing"), (VariableKind::String, "Texts"), (VariableKind::Boolean, "Switches")]
    {
        variables(doc, &all, kind, title, &mut out);
    }
    styles(doc, &mut out);
    components(doc, &mut out);
    out.trim_end().to_string() + "\n"
}

fn variables(doc: &Document, all: &[&VariableCollection], kind: VariableKind, title: &str, out: &mut String) {
    let mut begun = false;
    for c in all {
        let own: Vec<&Variable> = c.variables.iter().filter_map(|id| doc.variables.get(id)).filter(|v| v.kind == kind).collect();
        if own.is_empty() {
            continue;
        }
        if !begun {
            let _ = writeln!(out, "## {title}\n");
            begun = true;
        }
        let _ = writeln!(out, "### {}\n", plain(&c.name));
        let notes = own.iter().any(|v| !v.description.trim().is_empty());
        let css = kind != VariableKind::Boolean;
        let mut head = vec!["Name".to_string()];
        head.extend(css.then(|| "CSS".into()));
        head.extend(if c.modes.len() > 1 { c.modes.iter().map(|m| plain(&m.name)).collect() } else { vec!["Value".to_string()] });
        head.extend(notes.then(|| "Use".into()));
        let show = |v: &Variable, mode: &str| match v.values.get(mode).or_else(|| v.values.get(&c.default_mode)) {
            Some(VariableValue::Color(c)) => css_color(c, 1.),
            Some(VariableValue::Number(x)) => num(*x),
            Some(VariableValue::String(s)) => plain(s),
            Some(VariableValue::Boolean(b)) => if *b { "on" } else { "off" }.into(),
            Some(VariableValue::Alias(id)) => doc.variables.get(id).map_or_else(String::new, |v| format!("same as {}", plain(&v.name))),
            None => String::new(),
        };
        let rows: Vec<Vec<String>> = own
            .iter()
            .map(|v| {
                let mut row = vec![plain(&v.name)];
                row.extend(css.then(|| format!("`{}`", property(v))));
                row.extend(c.modes.iter().map(|m| show(v, &m.id)));
                row.extend(notes.then(|| plain(&v.description)));
                row
            })
            .collect();
        table(out, &head, &rows);
    }
}

fn styles(doc: &Document, out: &mut String) {
    let mut keys: Vec<&String> = doc.styles.keys().collect();
    keys.sort_by_cached_key(|k| (doc.style_name(k).to_lowercase(), (*k).clone()));
    let (mut text, mut fill, mut effect) = (Vec::new(), Vec::new(), Vec::new());
    for key in keys {
        let name = plain(doc.style_name(key));
        match &doc.styles[key] {
            Style::Text(t) => {
                let leading = match t.line_height {
                    LineHeight::Auto => "auto".into(),
                    LineHeight::Pixels(p) => format!("{}px", num(p)),
                    LineHeight::Percent(p) => num(p / 100.),
                };
                let weight = format!("{}{}", t.font_weight, if t.italic { " italic" } else { "" });
                text.push(vec![name, plain(&t.font_family), num(t.font_size), weight, leading, num(t.letter_spacing)]);
            }
            Style::Fill(paints) => {
                let shown = paints.iter().filter(|p| p.visible).map(|p| match &p.kind {
                    vds_doc::PaintKind::Image { .. } => "a picture".to_string(),
                    _ => vds_export::paint_css(p, vds_doc::Vec2::new(100., 100.)),
                });
                fill.push(vec![name, shown.collect::<Vec<_>>().join(", ")]);
            }
            Style::Effect(all) => {
                let one = |e: &Effect| match e {
                    Effect::DropShadow { color, offset, radius, spread, .. } => {
                        format!("shadow {} {} {} {} {}", num(offset.x), num(offset.y), num(*radius), num(*spread), css_color(color, 1.))
                    }
                    Effect::InnerShadow { color, offset, radius, spread, .. } => {
                        format!("inner shadow {} {} {} {} {}", num(offset.x), num(offset.y), num(*radius), num(*spread), css_color(color, 1.))
                    }
                    Effect::LayerBlur { radius, .. } => format!("blur {}", num(*radius)),
                    Effect::BackgroundBlur { radius, .. } => format!("background blur {}", num(*radius)),
                    Effect::Noise(_) => "noise".into(),
                    Effect::Texture(_) => "texture".into(),
                    Effect::Glass(_) => "glass".into(),
                };
                effect.push(vec![name, all.iter().filter(|e| e.visible()).map(one).collect::<Vec<_>>().join(", ")]);
            }
            Style::Grid(_) => {}
        }
    }
    let words = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    if !text.is_empty() {
        out.push_str("## Type\n\n");
        table(out, &words(&["Name", "Font", "Size", "Weight", "Line height", "Letter spacing"]), &text);
    }
    if !fill.is_empty() {
        out.push_str("## Color styles\n\n");
        table(out, &words(&["Name", "Value"]), &fill);
    }
    if !effect.is_empty() {
        out.push_str("## Effects\n\n");
        out.push_str("The numbers of a shadow are x, y, blur and spread.\n\n");
        table(out, &words(&["Name", "Value"]), &effect);
    }
}

fn components(doc: &Document, out: &mut String) {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for page in &doc.pages {
        doc.walk(*page, |n, _| {
            if matches!(n.kind, NodeKind::Component(_)) {
                let id = variant_set(doc, n.id).unwrap_or(n.id);
                if seen.insert(id) {
                    found.push(id);
                }
            }
        });
    }
    if found.is_empty() {
        return;
    }
    out.push_str("## Components\n\n");
    for n in found.iter().take(MAX_COMPONENTS).filter_map(|id| doc.get(*id)) {
        let _ = writeln!(out, "### {}\n", plain(&n.name));
        if !n.component.description.trim().is_empty() {
            let _ = writeln!(out, "{}\n", plain(&n.component.description));
        }
        if matches!(n.kind, NodeKind::Component(_)) {
            let _ = writeln!(out, "Size: {} by {}.\n", num(n.size.x), num(n.size.y));
        }
        let rows: Vec<Vec<String>> = n
            .component
            .props
            .iter()
            .map(|p| {
                let kind = match &p.kind {
                    PropKind::Boolean => "on or off".into(),
                    PropKind::Text => "text".into(),
                    PropKind::Variant { options } => format!("one of {}", options.iter().map(|o| plain(o)).collect::<Vec<_>>().join(", ")),
                    PropKind::InstanceSwap { .. } => "a component".into(),
                };
                let usual = match &p.default {
                    PropValue::Bool(b) => if *b { "on" } else { "off" }.into(),
                    PropValue::Text(s) | PropValue::Variant(s) => plain(s),
                    PropValue::Instance(id) => doc.get(*id).map_or_else(String::new, |n| plain(&n.name)),
                };
                vec![plain(&p.name), kind, usual]
            })
            .collect();
        if !rows.is_empty() {
            table(out, &["Property".into(), "Values".into(), "Default".into()], &rows);
        }
    }
    if found.len() > MAX_COMPONENTS {
        let _ = writeln!(out, "{} more components are not listed.", found.len() - MAX_COMPONENTS);
    }
}
