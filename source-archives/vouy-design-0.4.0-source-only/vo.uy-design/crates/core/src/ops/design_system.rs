//! One design system from several screens, applying it to other layers, and variations of a frame.

use vds_doc::{Color, Document, Effect, Node, NodeId, NodeKind, Paint, PaintKind, StyleProperty, VariableKind, VariableValue, Vec2};
use vds_engine::layout;

use super::colors::{hue_name, to_oklch};
use super::*;
use crate::editor::{EditError, EditResult, Editor};

/// A font family, weight, twice the size and whether it is italic, with the texts that have them.
type Font = ((String, u16, u32, bool), Vec<NodeId>);

/// Colours that differ by less than this in every channel are one colour.
const SAME: f32 = 2.5 / 255.;
/// Colours further apart than this, in OKLab, are left as they are.
const NEAR: f32 = 0.12;
const MAX_COLORS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemReport {
    pub colors: usize,
    pub text_styles: usize,
    pub radii: usize,
    /// Properties that now follow a variable or a style.
    pub linked: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variation {
    /// Light and dark change places.
    Dark,
    /// Strong colours get another hue.
    Accent,
    /// Rounder corners and soft shadows in place of lines.
    Soft,
}

impl Variation {
    pub const ALL: [Variation; 3] = [Variation::Dark, Variation::Accent, Variation::Soft];

    pub fn name(self) -> &'static str {
        match self {
            Variation::Dark => "dark",
            Variation::Accent => "new accent",
            Variation::Soft => "soft",
        }
    }
}

fn within(doc: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    let mut out = Vec::new();
    for id in ids {
        doc.walk(*id, |n, _| {
            if !out.contains(&n.id) {
                out.push(n.id);
            }
        });
    }
    out
}

fn text_of(n: &Node) -> Option<&vds_doc::TextProps> {
    match &n.kind {
        NodeKind::Text(t) => Some(t),
        _ => None,
    }
}

/// The solid colours of a layer with the key that a variable binds to.
fn solids(n: &Node) -> Vec<(String, Color)> {
    let fills = text_of(n).map_or(&n.fills, |t| &t.style.fills);
    let of = |list: &str, paints: &[Paint]| -> Vec<(String, Color)> {
        paints
            .iter()
            .enumerate()
            .filter_map(|(i, p)| match p.kind {
                PaintKind::Solid(c) if p.visible => Some((format!("{list}/{i}"), c)),
                _ => None,
            })
            .collect()
    };
    let mut out = of("fills", fills);
    if n.stroke.weight > 0. {
        out.extend(of("strokes", &n.stroke.paints));
    }
    out
}

fn close(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() <= SAME && (a.g - b.g).abs() <= SAME && (a.b - b.b).abs() <= SAME && (a.a - b.a).abs() <= SAME
}

fn lab(c: Color) -> [f32; 3] {
    let o = to_oklch(c);
    [o.l, o.c * o.h.cos(), o.c * o.h.sin()]
}

fn apart(a: Color, b: Color) -> f32 {
    let (x, y) = (lab(a), lab(b));
    ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2) + (a.a - b.a).powi(2)).sqrt()
}

/// Number and colour variables of the file with the value of their default mode.
fn values(doc: &Document, kind: VariableKind) -> Vec<(String, String, VariableValue)> {
    doc.variables
        .values()
        .filter(|v| v.kind == kind)
        .filter_map(|v| {
            let mode = &doc.variable_collections.get(&v.collection)?.default_mode;
            let value = match v.values.get(mode)? {
                VariableValue::Alias(to) => {
                    let t = doc.variables.get(to)?;
                    t.values.get(&doc.variable_collections.get(&t.collection)?.default_mode)?.clone()
                }
                other => other.clone(),
            };
            Some((v.id.clone(), v.name.clone(), value))
        })
        .collect()
}

fn weight_name(w: u16) -> &'static str {
    match w {
        0..=349 => "Light",
        350..=449 => "Regular",
        450..=549 => "Medium",
        550..=649 => "Semibold",
        _ => "Bold",
    }
}

fn color_name(c: Color) -> String {
    let o = to_oklch(c);
    let step = ((1. - o.l) * 10.).round().clamp(0., 10.) as u16 * 100;
    let hue = if o.c < 0.03 { "Gray" } else { hue_name(c) };
    format!("{hue} {step}")
}

fn free(base: &str, taken: &mut Vec<String>) -> String {
    let mut name = base.to_string();
    let mut k = 2;
    while taken.contains(&name) {
        name = format!("{base} {k}");
        k += 1;
    }
    taken.push(name.clone());
    name
}

impl Editor {
    /// Makes colour variables, text styles and corner variables from what the layers use more than once,
    /// and links the layers to them. Colours that are nearly the same become one. One undo step.
    pub fn extract_design_system(&mut self, ids: &[NodeId]) -> EditResult<SystemReport> {
        check_layers(&self.doc, ids)?;
        let all = within(&self.doc, ids);
        self.one_step(|e| {
            let mut report = SystemReport::default();

            // Text styles first, because a style also sets the colour of its text.
            let mut texts: Vec<Font> = Vec::new();
            for id in &all {
                let Some(n) = e.doc.get(*id) else { continue };
                let Some(t) = text_of(n).filter(|_| !n.style_refs.iter().any(|(k, _)| k == "text")) else { continue };
                let key = (t.style.font_family.clone(), t.style.font_weight, (t.style.font_size * 2.).round() as u32, t.style.italic);
                match texts.iter_mut().find(|g| g.0 == key) {
                    Some(g) => g.1.push(*id),
                    None => texts.push((key, vec![*id])),
                }
            }
            texts.sort_by_key(|g| std::cmp::Reverse(g.0.2));
            let mut names: Vec<String> = e.styles().into_iter().map(|s| s.name).collect();
            for ((_, weight, size, _), layers) in texts.into_iter().filter(|g| g.1.len() >= 2) {
                let name = free(&format!("Text/{} {}", size as f32 / 2., weight_name(weight)), &mut names);
                let key = e.create_style(&name, StyleProperty::Text, layers[0])?;
                let colors: Vec<(NodeId, Vec<Paint>)> = layers.iter().filter_map(|id| Some((*id, text_of(e.doc.get(*id)?)?.style.fills.clone()))).collect();
                e.apply_style(&layers[1..], &key)?;
                // Each text keeps its colour.
                e.transact(|doc, tx| {
                    for (id, fills) in colors {
                        if let Some(n) = tx.ed.node(doc, id)
                            && let NodeKind::Text(t) = &mut n.kind
                        {
                            t.style.fills = fills;
                        }
                    }
                    Ok(())
                })?;
                report.text_styles += 1;
                report.linked += layers.len();
            }

            let mut colors: Vec<(Color, Vec<(NodeId, String)>)> = Vec::new();
            for id in &all {
                let Some(n) = e.doc.get(*id) else { continue };
                for (key, c) in solids(n).into_iter().filter(|(key, _)| !n.variables.bindings.contains_key(key)) {
                    match colors.iter_mut().find(|g| close(g.0, c)) {
                        Some(g) => g.1.push((*id, key)),
                        None => colors.push((c, vec![(*id, key)])),
                    }
                }
            }
            colors.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
            colors.retain(|g| g.1.len() >= 2);
            colors.truncate(MAX_COLORS);
            let known = values(&e.doc, VariableKind::Color);
            let mut names: Vec<String> = known.iter().map(|k| k.1.clone()).collect();
            let mut collection = None;
            for (color, uses) in colors {
                let there = known.iter().find(|k| matches!(&k.2, VariableValue::Color(c) if close(*c, color)));
                let id = match there {
                    Some(k) => k.0.clone(),
                    None => {
                        let at = e.named_collection(&mut collection, "Colors")?;
                        report.colors += 1;
                        e.add_variable(&at, &free(&color_name(color), &mut names), VariableKind::Color, Some(VariableValue::Color(color)))?
                    }
                };
                for (node, key) in uses {
                    e.bind(&[node], &key, &id)?;
                    report.linked += 1;
                }
            }

            let mut radii: Vec<(u32, Vec<NodeId>)> = Vec::new();
            for id in &all {
                let Some(n) = e.doc.get(*id) else { continue };
                let r = n.corner_radii;
                let round = matches!(n.kind, NodeKind::Frame(_) | NodeKind::Rectangle);
                if !round
                    || r[0] <= 0.
                    || r.iter().any(|v| *v != r[0])
                    || r[0] * 2. >= n.size.x.min(n.size.y)
                    || n.variables.bindings.keys().any(|k| k.contains("Radius"))
                {
                    continue;
                }
                let key = (r[0] * 2.).round() as u32;
                match radii.iter_mut().find(|g| g.0 == key) {
                    Some(g) => g.1.push(*id),
                    None => radii.push((key, vec![*id])),
                }
            }
            radii.sort_by_key(|g| g.0);
            let known = values(&e.doc, VariableKind::Number);
            let mut names: Vec<String> = known.iter().map(|k| k.1.clone()).collect();
            let mut collection = None;
            for (double, layers) in radii.into_iter().filter(|g| g.1.len() >= 2) {
                let at = e.named_collection(&mut collection, "Corners")?;
                let value = double as f32 / 2.;
                let id = e.add_variable(&at, &free(&format!("Radius/{value}"), &mut names), VariableKind::Number, Some(VariableValue::Number(value)))?;
                e.bind(&layers, "cornerRadius", &id)?;
                report.radii += 1;
                report.linked += layers.len();
            }
            if report.linked == 0 {
                return Err(EditError::invalid("These layers have no color, text or corner that is used twice."));
            }
            Ok(report)
        })
    }

    fn named_collection(&mut self, known: &mut Option<String>, name: &str) -> EditResult<String> {
        if let Some(id) = known {
            return Ok(id.clone());
        }
        let id = match self.doc.variable_collections.iter().find(|(_, c)| c.name == name) {
            Some((id, _)) => id.clone(),
            None => self.add_variable_collection(name)?,
        };
        *known = Some(id.clone());
        Ok(id)
    }

    /// Links layers to the colour variables, text styles and corner variables of the file that are
    /// nearest to what they show. What is far from all of them stays. One undo step.
    pub fn apply_design_system(&mut self, ids: &[NodeId]) -> EditResult<SystemReport> {
        check_layers(&self.doc, ids)?;
        let colors: Vec<(String, Color)> = values(&self.doc, VariableKind::Color)
            .into_iter()
            .filter_map(|(id, _, v)| match v {
                VariableValue::Color(c) => Some((id, c)),
                _ => None,
            })
            .collect();
        let radii: Vec<(String, f32)> = values(&self.doc, VariableKind::Number)
            .into_iter()
            .filter(|(_, name, _)| name.to_lowercase().contains("radius"))
            .filter_map(|(id, _, v)| match v {
                VariableValue::Number(n) => Some((id, n)),
                _ => None,
            })
            .collect();
        let styles: Vec<(String, f32, u16)> = self
            .styles()
            .into_iter()
            .filter(|s| s.property == StyleProperty::Text)
            .filter_map(|s| match self.doc.styles.get(&s.key)? {
                vds_doc::Style::Text(t) => Some((s.key.clone(), t.font_size, t.font_weight)),
                _ => None,
            })
            .collect();
        if colors.is_empty() && styles.is_empty() && radii.is_empty() {
            return Err(EditError::invalid("This file has no color variables or text styles yet."));
        }
        let all = within(&self.doc, ids);
        self.one_step(|e| {
            let mut report = SystemReport::default();
            let (mut used_colors, mut used_styles, mut used_radii) = (Vec::new(), Vec::new(), Vec::new());
            for id in all {
                let Some(n) = e.doc.get(id) else { continue };
                let n = n.clone();
                if let Some(t) = text_of(&n) {
                    let off = |s: &(String, f32, u16)| (s.1 - t.style.font_size).abs() + f32::from(s.2.abs_diff(t.style.font_weight)) / 100.;
                    let fits = styles.iter().filter(|s| (s.1 - t.style.font_size).abs() <= 2. && s.2.abs_diff(t.style.font_weight) <= 100);
                    if let Some(style) = fits.min_by(|a, b| off(a).total_cmp(&off(b))) {
                        let fills = t.style.fills.clone();
                        e.apply_style(&[id], &style.0)?;
                        e.transact(|doc, tx| {
                            if let Some(n) = tx.ed.node(doc, id)
                                && let NodeKind::Text(t) = &mut n.kind
                            {
                                t.style.fills = fills;
                            }
                            Ok(())
                        })?;
                        used_styles.push(style.0.clone());
                        report.linked += 1;
                    }
                }
                for (key, c) in solids(&n) {
                    let nearest = colors.iter().min_by(|a, b| apart(a.1, c).total_cmp(&apart(b.1, c)));
                    if let Some((var, to)) = nearest.filter(|k| apart(k.1, c) <= NEAR && (k.1.a - c.a).abs() < 0.05)
                        && (n.variables.bindings.get(&key) != Some(var) || *to != c)
                    {
                        e.bind(&[id], &key, var)?;
                        used_colors.push(var.clone());
                        report.linked += 1;
                    }
                }
                let r = n.corner_radii[0];
                if matches!(n.kind, NodeKind::Frame(_) | NodeKind::Rectangle) && r > 0. && n.corner_radii == [r; 4] && r * 2. < n.size.x.min(n.size.y) {
                    let nearest = radii.iter().min_by(|a, b| (a.1 - r).abs().total_cmp(&(b.1 - r).abs()));
                    if let Some((var, to)) = nearest.filter(|k| (k.1 - r).abs() <= 4.)
                        && (n.variables.bindings.values().all(|v| v != var) || *to != r)
                    {
                        e.bind(&[id], "cornerRadius", var)?;
                        used_radii.push(var.clone());
                        report.linked += 1;
                    }
                }
            }
            let distinct = |mut v: Vec<String>| {
                v.sort();
                v.dedup();
                v.len()
            };
            (report.colors, report.text_styles, report.radii) = (distinct(used_colors), distinct(used_styles), distinct(used_radii));
            Ok(report)
        })
    }

    /// Copies of a frame to the right of it, each with another look. One undo step.
    pub fn make_variations(&mut self, id: NodeId, kinds: &[Variation]) -> EditResult<Vec<NodeId>> {
        check_layers(&self.doc, &[id])?;
        let frame = self.doc.get(id).filter(|n| n.kind.frame_props().is_some());
        let frame = frame.ok_or_else(|| EditError::invalid("Variations are made of a frame."))?;
        let (width, name) = (frame.size.x, frame.name.clone());
        if kinds.is_empty() {
            return Err(EditError::invalid("Name at least one variation."));
        }
        self.one_step(|e| {
            let mut out = Vec::new();
            for (i, kind) in kinds.iter().enumerate() {
                let step = (width + 80.) * (i + 1) as f32;
                let copy = e.duplicate(&[id], Vec2::new(step, 0.))?;
                let copy = *copy.first().ok_or_else(|| EditError::invalid("The frame could not be copied."))?;
                e.rename(copy, &format!("{name}, {}", kind.name()))?;
                e.restyle(copy, *kind)?;
                out.push(copy);
            }
            Ok(out)
        })
    }

    fn restyle(&mut self, id: NodeId, kind: Variation) -> EditResult {
        let all = within(&self.doc, &[id]);
        self.transact(|doc, tx| {
            for at in &all {
                let Some(n) = tx.ed.node(doc, *at) else { continue };
                match kind {
                    Variation::Dark | Variation::Accent => {
                        let turn = |c: Color| {
                            let mut o = to_oklch(c);
                            match kind {
                                // Paper becomes almost black and ink almost white. Strong colours stay.
                                Variation::Dark if o.c < 0.08 || o.l > 0.85 => o.l = 1.16 - o.l.max(0.16),
                                Variation::Accent if o.c >= 0.08 => o.h += 2.4,
                                _ => return c,
                            }
                            super::colors::from_oklch(o).with_alpha(c.a)
                        };
                        let paint = |p: &mut Paint| match &mut p.kind {
                            PaintKind::Solid(c) => *c = turn(*c),
                            PaintKind::LinearGradient { stops, .. } | PaintKind::RadialGradient { stops, .. } => {
                                stops.iter_mut().for_each(|s| s.color = turn(s.color));
                            }
                            _ => {}
                        };
                        n.fills.iter_mut().for_each(paint);
                        n.stroke.paints.iter_mut().for_each(paint);
                        if let NodeKind::Text(t) = &mut n.kind {
                            t.style.fills.iter_mut().for_each(paint);
                        }
                        // The new colours no longer follow variables or styles.
                        n.variables.bindings.retain(|k, _| !(k.starts_with("fills/") || k.starts_with("strokes/")));
                        n.style_refs.remove("fill");
                        n.style_refs.remove("stroke");
                    }
                    Variation::Soft => {
                        let half = n.size.x.min(n.size.y) / 2.;
                        if matches!(n.kind, NodeKind::Frame(_) | NodeKind::Rectangle) && *at != all[0] && n.corner_radii != [0.; 4] {
                            n.corner_radii = n.corner_radii.map(|r| if r > 0. { (r * 1.8).round().min(half) } else { 0. });
                            n.variables.bindings.retain(|k, _| !k.contains("Radius"));
                            if n.stroke.weight > 0. && !n.stroke.paints.is_empty() && half > 24. {
                                n.stroke.paints.clear();
                                n.variables.bindings.retain(|k, _| !k.starts_with("strokes/"));
                                n.effects.push(Effect::DropShadow {
                                    color: Color::BLACK.with_alpha(0.1),
                                    offset: Vec2::new(0., 6.),
                                    radius: 24.,
                                    spread: 0.,
                                    visible: true,
                                    show_behind: false,
                                });
                            }
                        }
                    }
                }
                layout::relayout_around(doc, &mut tx.ed, *at);
            }
            Ok(())
        })?;
        Ok(())
    }
}
