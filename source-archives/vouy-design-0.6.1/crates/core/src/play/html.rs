//! A prototype as one HTML file that plays in a browser without any other file or the network.
//!
//! What does not move by itself is one picture. Frames that scroll, layers that stay in place
//! and copies that change their variant are parts of their own.

use std::collections::{BTreeSet, HashMap, HashSet};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use vds_doc::motion::evaluate_node;
use vds_doc::{
    Action, Affine, BlendMode, Color, Direction, Document, Easing, Effect, FieldKind, NodeId, NodeKind, OverlayPosition, Reaction, Rect, Transition,
    TransitionKind, Trigger, Vec2, instance_component, resolve_node, variant_set,
};
use vds_render::tiny_skia::Pixmap;

use super::smart::{Part, Tree, is_opaque};
use super::{ease, length, preview, stage};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::prototype::{device_size, key_name, prototype_of, screen_of, web_address};

const SCRIPT: &str = include_str!("html.js");
const STYLE: &str = include_str!("html.css");

const MAX_SCREENS: usize = 200;
const MAX_STATES: usize = 24;
const MAX_FILMS: usize = 40;
const FILM_STEPS: usize = 24;
const MAX_PICTURE: f32 = 40_000_000.;
const MAX_BYTES: usize = 300_000_000;

pub struct HtmlExport {
    pub html: String,
    /// How many frames are in it.
    pub screens: usize,
    /// What plays differently there than in the app, in sentences.
    pub notes: Vec<String>,
}

/// Exports the frame `start` and everything that links lead to from there. Pictures have
/// `scale` pixels for each unit, from 0.5 to 4.
pub fn export_html(doc: &Document, start: NodeId, scale: f32) -> EditResult<HtmlExport> {
    if !(0.5..=4.).contains(&scale) {
        return Err(EditError::invalid("Choose a scale from 0.5 to 4."));
    }
    let start = super::Player::new(doc, start)?.frame();
    let mut w = Writer {
        ed: Editor::open(doc.clone()),
        doc,
        scale,
        device: device_size(&doc.prototype_device),
        screens: vec![start],
        images: Vec::new(),
        known: HashMap::new(),
        films: Vec::new(),
        by_film: HashMap::new(),
        notes: BTreeSet::new(),
        bytes: 0,
        inside: Vec::new(),
        here: start,
        fields: HashMap::new(),
        errors: HashSet::new(),
    };
    w.blank_fields();
    let mut out = Vec::new();
    while let Some(id) = w.screens.get(out.len()).copied() {
        out.push(w.screen(id)?);
    }
    let name = doc.get(start).map(|n| n.name.clone()).unwrap_or_default();
    let background = doc.prototype_device.background.unwrap_or(Color::BLACK);
    let data = json!({
        "start": 0,
        "size": w.device.map(|s| [s.x, s.y]),
        "screens": out,
        "images": w.images,
        "films": w.films,
        "ask": "Open this page in a new tab?",
    });
    // Names and texts come from the file. In here nothing in them can end the element.
    let data = serde_json::to_string(&data).map_err(|_| EditError::invalid("The prototype could not be written."))?.replace('<', "\\u003c");
    let style = format!("{STYLE}body{{background:{}}}", css(background));
    let hash = |s: &str| STANDARD.encode(Sha256::digest(s.as_bytes()));
    let html = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
        <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; script-src 'sha256-{}'; style-src 'sha256-{}'; base-uri 'none'; form-action 'none'\">\n\
        <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>{style}</style>\n</head>\n<body>\n\
        <div id=\"stage\"></div>\n<script type=\"application/json\" id=\"data\">{data}</script>\n<script>{SCRIPT}</script>\n</body>\n</html>\n",
        hash(SCRIPT),
        hash(&style),
        escape(&name),
    );
    Ok(HtmlExport { html, screens: out.len(), notes: w.notes.into_iter().map(String::from).collect() })
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn css(c: Color) -> String {
    let v = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("rgba({},{},{},{})", v(c.r), v(c.g), v(c.b), c.a.clamp(0., 1.))
}

struct Writer<'a> {
    /// A copy, whose instances are switched to take pictures of their variants.
    ed: Editor,
    doc: &'a Document,
    scale: f32,
    device: Option<Vec2>,
    screens: Vec<NodeId>,
    images: Vec<String>,
    known: HashMap<[u8; 32], usize>,
    films: Vec<Vec<String>>,
    by_film: HashMap<(NodeId, NodeId, String), usize>,
    notes: BTreeSet<&'static str>,
    bytes: usize,
    /// Copies whose variants are being written, to stop at one inside itself.
    inside: Vec<NodeId>,
    here: NodeId,
    /// What an input box needs, by the layer that is the field.
    fields: HashMap<NodeId, Value>,
    /// Layers that only show while a field is not accepted.
    errors: HashSet<NodeId>,
}

impl Writer<'_> {
    fn screen(&mut self, id: NodeId) -> EditResult<Value> {
        self.here = id;
        let size = self.doc.get(id).map(|n| n.size).unwrap_or_default();
        let screen = self.device.unwrap_or(size);
        let name = self.doc.get(id).map(|n| n.name.clone()).unwrap_or_default();
        let Some(mut tree) = stage::layers(&self.ed.doc, id, 0, Some(screen), None, &|_| Vec2::ZERO) else {
            return Ok(json!({ "id": id.0, "name": name, "s": [size.x, size.y], "solid": false, "items": [] }));
        };
        tree.node.transform = Affine::IDENTITY;
        let solid = stage::covers(&tree, screen);
        let shown = tree.node.size;
        let items = self.items(std::slice::from_ref(&tree), &mut Vec::new())?;
        let line = self.doc.page_of(id).map(|p| self.doc.timeline(p)).unwrap_or_default();
        let linked = prototype_of(self.doc, id).scroll_linked;
        Ok(
            json!({ "id": id.0, "name": name, "s": [shown.x, shown.y], "solid": solid, "items": items, "ms": line.duration_ms, "loop": line.looping, "linked": linked }),
        )
    }

    /// Takes the text out of form fields, which the page draws as input boxes.
    fn blank_fields(&mut self) {
        let ids: Vec<NodeId> = self.doc.nodes.keys().copied().collect();
        for id in ids {
            let Some(field) = prototype_of(&self.ed.doc, id).field.clone() else { continue };
            self.errors.extend(field.error);
            let mut text = None;
            self.doc.walk(id, |n, _| {
                if text.is_none() && matches!(n.kind, NodeKind::Text(_)) {
                    text = Some(n.id);
                }
            });
            let Some(text) = text else { continue };
            let mut at = Affine::IDENTITY;
            let mut next = self.doc.get(text).filter(|_| text != id);
            while let Some(n) = next.filter(|n| n.id != id) {
                at = n.transform * at;
                next = n.parent.and_then(|p| self.doc.get(p));
            }
            let Some(n) = self.ed.doc.get_mut(text) else { continue };
            let size = n.size;
            let paint = n.fills.iter().find_map(|p| match p.kind {
                vds_doc::PaintKind::Solid(c) if p.visible => Some(css(c)),
                _ => None,
            });
            let NodeKind::Text(t) = &mut n.kind else { continue };
            let kind = match field.kind {
                FieldKind::Text => "text",
                FieldKind::Email => "email",
                FieldKind::Number => "number",
                FieldKind::Password => "password",
            };
            self.fields.insert(
                id,
                json!({
                    "type": kind, "required": field.required, "min": field.min_length, "error": field.error.map(|e| e.0),
                    "hint": std::mem::take(&mut t.content), "font": t.style.font_size, "color": paint,
                    "r": [at.tx, at.ty, size.x, size.y],
                }),
            );
            t.runs.clear();
            t.lists.clear();
        }
    }

    /// The moments of a layer with a timeline, as transforms and opacities.
    fn moments(&mut self, t: &Tree) -> Option<Value> {
        let base = self.ed.doc.get(t.key.id).filter(|n| t.key.part == Part::Layer && !n.motion.is_empty())?;
        let base = resolve_node(&self.ed.doc, base).into_owned();
        let line = self.ed.doc.page_of(base.id).map(|p| self.ed.doc.timeline(p)).unwrap_or_default();
        let steps = (line.duration_ms / 33).clamp(2, 120);
        let mut plain = true;
        let list: Vec<Value> = (0..=steps)
            .map(|i| {
                let mut n = base.clone();
                evaluate_node(&base, line.duration_ms as f32 * i as f32 / steps as f32).apply_to(&base, &mut n);
                plain &= n.size == base.size && n.fills == base.fills && n.effects == base.effects;
                // The place in the frame as it was taken, moved as far as the timeline moves it.
                let mut at = n.transform;
                at.tx += t.node.transform.tx - base.transform.tx;
                at.ty += t.node.transform.ty - base.transform.ty;
                json!([at.a, at.b, at.c, at.d, at.tx, at.ty, n.opacity])
            })
            .collect();
        if !plain {
            self.notes.insert("Only position, size of scale, rotation and opacity of the timeline play in the exported file.");
        }
        Some(Value::Array(list))
    }

    /// Layers next to each other as pictures, parts and clickable areas, back to front.
    fn items(&mut self, trees: &[Tree], up: &mut Vec<u64>) -> EditResult<Vec<Value>> {
        let mut out = Vec::new();
        // A mask works on what comes after it, so those cannot be taken apart.
        let whole = trees.iter().any(|t| t.node.is_mask);
        if whole && trees.iter().any(|t| self.is_live(t)) {
            self.notes.insert("Layers under a mask do not scroll or change in the exported file.");
        }
        let mut run: Vec<Tree> = Vec::new();
        for t in trees {
            if whole || !self.is_live(t) {
                run.push(t.clone());
                continue;
            }
            self.flush(&mut run, up, &mut out)?;
            out.push(self.part(t, up)?);
        }
        self.flush(&mut run, up, &mut out)?;
        Ok(out)
    }

    fn flush(&mut self, run: &mut Vec<Tree>, up: &mut Vec<u64>, out: &mut Vec<Value>) -> EditResult {
        if run.is_empty() {
            return Ok(());
        }
        let run = std::mem::take(run);
        if !out.is_empty() {
            self.warn_behind(&run);
        }
        out.extend(self.picture(&run)?);
        let mut spots = Vec::new();
        for t in &run {
            self.spots(t, Affine::IDENTITY, up, &mut spots);
        }
        // Something that lets no clicks through only matters above something that takes them.
        let first = spots.iter().position(|s| s["k"] == "spot").unwrap_or(spots.len());
        out.extend(spots.into_iter().enumerate().filter(|(i, s)| *i >= first || s["k"] == "spot").map(|(_, s)| s));
        Ok(())
    }

    /// Whether something in here moves or changes apart from the layers around it.
    fn is_live(&self, t: &Tree) -> bool {
        if t.key.part == Part::Layer {
            let doc = &self.ed.doc;
            let p = prototype_of(doc, t.key.id);
            let own = p.drag.is_some() || p.field.is_some() || self.errors.contains(&t.key.id);
            let moves = doc.get(t.key.id).is_some_and(|n| !n.motion.is_empty());
            if own || moves || !p.sticky_children.is_empty() || self.range(t) != Vec2::ZERO || self.states(t.key.id).len() > 1 {
                return true;
            }
        }
        !matches!(t.node.kind, NodeKind::BooleanOp(_)) && t.kids.iter().any(|k| self.is_live(k))
    }

    fn range(&self, t: &Tree) -> Vec2 {
        let screen = (t.key.id == self.here).then(|| self.device.unwrap_or(t.node.size));
        stage::scroll_area(&self.ed.doc, t.key.id, screen).range
    }

    /// The variants that the copy `id` can change to, the one it has first.
    fn states(&self, id: NodeId) -> Vec<NodeId> {
        let doc = &self.ed.doc;
        let Some(now) = doc.get(id).and_then(instance_component).filter(|_| !self.inside.contains(&id)) else { return Vec::new() };
        let Some(set) = variant_set(doc, now) else { return vec![now] };
        let mut found = vec![now];
        let mut next = 0;
        while let Some(at) = found.get(next).copied() {
            next += 1;
            // The variants themselves say where they lead. What the copy adds is only in the first.
            for root in if next == 1 { vec![id, at] } else { vec![at] } {
                doc.walk(root, |n, _| {
                    for r in &prototype_of(doc, n.id).reactions {
                        crate::ops::prototype::each_action(&r.actions, &mut |a| {
                            if let Action::ChangeTo { dest } = a
                                && variant_set(doc, *dest) == Some(set)
                                && doc.get(*dest).is_some_and(|n| matches!(n.kind, NodeKind::Component(_)))
                                && !found.contains(dest)
                                && found.len() < MAX_STATES
                            {
                                found.push(*dest);
                            }
                        });
                    }
                });
            }
        }
        found
    }

    fn part(&mut self, t: &Tree, up: &mut Vec<u64>) -> EditResult<Value> {
        let states = self.states(t.key.id);
        if states.len() < 2 {
            return self.frame(t, up);
        }
        let id = t.key.id;
        self.inside.push(id);
        let mut out = serde_json::Map::new();
        for variant in &states {
            if self.ed.swap_instance(id, *variant).is_err() {
                continue;
            }
            // Only the copy itself, at its place, is taken from here on.
            let Some(mut tree) = stage::layers(&self.ed.doc, id, 0, None, None, &|_| Vec2::ZERO) else { continue };
            let at = tree.node.transform;
            // While scrolled layers keep their place, the copy may be one that stays where it is.
            let at = if t.node.size == tree.node.size { t.node.transform } else { at };
            tree.node.transform = Affine::IDENTITY;
            let size = tree.node.size;
            let items = self.items(std::slice::from_ref(&tree), up)?;
            out.insert(variant.0.to_string(), json!({ "s": [size.x, size.y], "t": matrix(&at), "items": items }));
        }
        self.inside.pop();
        if let Some(first) = states.first() {
            let _ = self.ed.swap_instance(id, *first);
        }
        self.warn(t);
        Ok(json!({ "k": "copy", "id": id.0, "s": [t.node.size.x, t.node.size.y], "now": states[0].0.to_string(), "states": out }))
    }

    /// A frame or group whose layers are taken apart.
    fn frame(&mut self, t: &Tree, up: &mut Vec<u64>) -> EditResult<Value> {
        let (doc, id) = (&self.ed.doc, t.key.id);
        let props = prototype_of(doc, id).into_owned();
        let range = self.range(t);
        self.warn(t);
        // The frame alone, then what is in it.
        let mut own = t.clone();
        own.node.transform = Affine::IDENTITY;
        own.node.opacity = 1.;
        let fixed = |k: &Tree| k.key.part == Part::Layer && props.fixed_children.contains(&k.key.id);
        own.kids.clear();
        let back = self.picture(&[own.clone()])?;
        let mut spots = Vec::new();
        self.spots(&own, Affine::IDENTITY, &mut up.clone(), &mut spots);
        let back: Vec<Value> = back.into_iter().chain(spots).collect();
        let is_spot = self.has_spot(id);
        if is_spot {
            up.push(id.0);
        }
        let (mut kids, mut top) = (Vec::new(), Vec::new());
        let (on_top, moving): (Vec<Tree>, Vec<Tree>) = t.kids.iter().cloned().partition(fixed);
        self.warn_behind(&on_top);
        if t.node.fills.iter().any(|p| p.visible && !matches!(p.kind, vds_doc::PaintKind::Solid(_))) {
            self.warn_behind(&moving);
        }
        let mut run = Vec::new();
        for k in moving {
            if !props.sticky_children.contains(&k.key.id) || k.key.part != Part::Layer {
                run.push(k);
                continue;
            }
            kids.extend(self.items(&std::mem::take(&mut run), up)?);
            self.warn_behind(std::slice::from_ref(&k));
            let at = [k.node.transform.tx, k.node.transform.ty];
            let size = k.node.size;
            kids.push(json!({ "k": "box", "id": 0, "s": [size.x, size.y], "o": 1, "stick": at, "back": [], "kids": self.items(&[k], up)?, "top": [] }));
        }
        kids.extend(self.items(&run, up)?);
        top.extend(self.items(&on_top, up)?);
        if is_spot {
            up.pop();
        }
        let anim = self.moments(t);
        let drag = props
            .drag
            .as_ref()
            .map(|d| json!({ "min": [d.min.x, d.min.y], "max": [d.max.x, d.max.y], "snaps": d.snaps.iter().map(|s| [s.x, s.y]).collect::<Vec<_>>() }));
        let field = self.fields.get(&id).cloned();
        let hidden = self.errors.contains(&id);
        let clip = t.node.kind.frame_props().is_some_and(|f| f.clips_content);
        let round = clip && t.node.corner_radii != [0.; 4];
        Ok(json!({
            "k": "box",
            "id": id.0,
            "s": [t.node.size.x, t.node.size.y],
            "t": matrix(&t.node.transform),
            "o": t.node.opacity,
            "clip": clip,
            "q": round.then_some(t.node.corner_radii),
            "roll": (range != Vec2::ZERO).then_some([range.x, range.y]),
            "back": back,
            "kids": kids,
            "top": top,
            "anim": anim,
            "drag": drag,
            "field": field,
            "hidden": hidden,
        }))
    }

    /// Says what is lost when a layer is taken apart.
    fn warn(&mut self, t: &Tree) {
        let n = &t.node;
        if blurs_behind(n) {
            self.notes.insert("Glass and background blur on frames that scroll or change do not show what is behind them in the exported file.");
        }
        if !matches!(n.blend, BlendMode::Normal | BlendMode::PassThrough) || n.effects.iter().any(|e| matches!(e, Effect::LayerBlur { visible: true, .. })) {
            self.notes.insert("Blend modes and layer blur on frames that scroll or change are left out of the exported file.");
        }
    }

    /// Glass in a picture of its own has nothing to blur there.
    fn warn_behind(&mut self, trees: &[Tree]) {
        fn any(t: &Tree) -> bool {
            blurs_behind(&t.node) || t.kids.iter().any(any)
        }
        if trees.iter().any(any) {
            self.notes.insert("Glass and background blur show only the layers that move together with them in the exported file.");
        }
    }

    fn has_spot(&self, id: NodeId) -> bool {
        let p = prototype_of(&self.ed.doc, id);
        !p.reactions.is_empty() || p.drag.is_some() || p.field.is_some()
    }

    /// The areas that take or stop clicks, back to front.
    fn spots(&mut self, t: &Tree, parent: Affine, up: &mut Vec<u64>, out: &mut Vec<Value>) {
        let n = &t.node;
        let at = parent * n.transform;
        let (id, size) = (t.key.id, [n.size.x, n.size.y]);
        let solid = n.opacity >= 1. && !n.is_mask && n.fills.iter().any(is_opaque);
        let on = if t.key.part == Part::Layer { self.reactions(id) } else { Vec::new() };
        let spot = !on.is_empty() || (t.key.part == Part::Layer && self.has_spot(id));
        if spot {
            out.push(json!({ "k": "spot", "id": id.0, "s": size, "t": matrix(&at), "on": on, "up": solid.then(|| up.clone()) }));
            up.push(id.0);
        } else if solid {
            out.push(json!({ "k": "cover", "s": size, "t": matrix(&at), "up": up.clone() }));
        }
        if !matches!(n.kind, NodeKind::BooleanOp(_)) {
            for k in &t.kids {
                self.spots(k, at, up, out);
            }
        }
        if spot {
            up.pop();
        }
    }

    fn reactions(&mut self, id: NodeId) -> Vec<Value> {
        let props = prototype_of(&self.ed.doc, id).into_owned();
        props.reactions.iter().filter_map(|r| self.reaction(id, r)).collect()
    }

    fn reaction(&mut self, id: NodeId, r: &Reaction) -> Option<Value> {
        let (when, wait, key) = match &r.trigger {
            Trigger::OnClick => ("click", 0, None),
            Trigger::OnDrag => ("drag", 0, None),
            Trigger::WhileHovering => ("hovering", 0, None),
            Trigger::WhilePressing => ("pressing", 0, None),
            Trigger::MouseEnter { delay_ms } => ("enter", *delay_ms, None),
            Trigger::MouseLeave { delay_ms } => ("leave", *delay_ms, None),
            Trigger::MouseDown { delay_ms } => ("down", *delay_ms, None),
            Trigger::MouseUp { delay_ms } => ("up", *delay_ms, None),
            Trigger::AfterDelay { delay_ms } => ("after", *delay_ms, None),
            Trigger::KeyPress { keys } => ("key", 0, Some(json!(key_name(keys)?))),
            Trigger::GamepadPress { .. } => return None,
            Trigger::InView => ("inview", 0, None),
            Trigger::ScrollPast { at } => ("scrolled", 0, Some(json!(at))),
            Trigger::PointerPast { x, y } => ("point", 0, Some(json!([x, y]))),
            Trigger::LongPress { delay_ms } => ("long", *delay_ms, None),
            Trigger::Swipe { way } => ("swipe", 0, Some(json!(format!("{way:?}").to_lowercase()))),
            Trigger::Pinch { apart } => ("pinch", 0, Some(json!(apart))),
            Trigger::WhileFocused => ("focus", 0, None),
            Trigger::ValueChange { .. } => {
                self.notes.insert("Variables and conditions do nothing in the exported file.");
                return None;
            }
        };
        let mut actions = Vec::new();
        for a in &r.actions {
            actions.extend(self.action(id, a));
        }
        if actions.is_empty() {
            return None;
        }
        let to = r.actions.iter().find_map(|a| if let Action::Navigate { dest, .. } = a { Some(*dest) } else { None });
        let mut motion = r.transition.as_ref().filter(|t| length(t) > 0.).map(motion);
        if let (Some(m), Some(t)) = (&mut motion, &r.transition) {
            if t.kind == TransitionKind::SmartAnimate {
                let film = to.and_then(|to| self.film(to, t));
                if film.is_none() {
                    self.notes.insert("Smart animate between overlays or variants is a dissolve in the exported file.");
                }
                m["film"] = json!(film);
                if film.is_none() {
                    m.as_object_mut()?.remove("film");
                }
            }
            if r.actions.iter().any(|a| matches!(a, Action::ScrollTo { .. })) {
                m["curve"] = json!((0..=30).map(|i| ease(&t.easing, i as f32 / 30.)).collect::<Vec<_>>());
            }
        }
        Some(json!({ "when": when, "wait": wait, "key": key, "do": actions, "move": motion }))
    }

    fn target(&mut self, dest: NodeId) -> Option<usize> {
        let id = screen_of(self.doc, dest).filter(|d| self.doc.get(*d).is_some_and(|n| n.visible && n.size.x > 0. && n.size.y > 0.))?;
        if let Some(at) = self.screens.iter().position(|s| *s == id) {
            return Some(at);
        }
        if self.screens.len() >= MAX_SCREENS {
            self.notes.insert("Only the first 200 frames are in the exported file.");
            return None;
        }
        self.screens.push(id);
        Some(self.screens.len() - 1)
    }

    fn action(&mut self, id: NodeId, a: &Action) -> Option<Value> {
        Some(match a {
            Action::Navigate { dest, preserve_scroll } => json!({ "a": "go", "to": self.target(*dest)?, "keep": preserve_scroll }),
            Action::Back => json!({ "a": "back" }),
            Action::OpenOverlay { dest, position, offset, close_on_click_outside, background } => {
                let at = match position {
                    OverlayPosition::Center => "middle center",
                    OverlayPosition::TopLeft => "top left",
                    OverlayPosition::TopCenter => "top center",
                    OverlayPosition::TopRight => "top right",
                    OverlayPosition::BottomLeft => "bottom left",
                    OverlayPosition::BottomCenter => "bottom center",
                    OverlayPosition::BottomRight => "bottom right",
                    OverlayPosition::Manual => "manual",
                };
                json!({ "a": "open", "to": self.target(*dest)?, "at": at, "off": [offset.x, offset.y], "outside": close_on_click_outside, "shade": background.map(css) })
            }
            Action::SwapOverlay { dest } => json!({ "a": "swap", "to": self.target(*dest)? }),
            Action::CloseOverlay => json!({ "a": "close" }),
            Action::OpenUrl { url, .. } => json!({ "a": "link", "url": web_address(url)? }),
            Action::ChangeTo { dest } => {
                let doc = &self.ed.doc;
                let set = variant_set(doc, *dest)?;
                let around = std::iter::successors(doc.get(id), |n| n.parent.and_then(|p| doc.get(p)));
                around.filter_map(instance_component).find(|c| variant_set(doc, *c) == Some(set))?;
                json!({ "a": "variant", "to": dest.0.to_string() })
            }
            Action::ScrollTo { dest, offset } => {
                let doc = &self.ed.doc;
                let (mut at, mut next, mut list) = (Affine::IDENTITY, Some(doc.get(*dest)?), Vec::new());
                while let Some(n) = next {
                    if n.id != *dest && n.kind.frame_props().is_some() {
                        list.push(json!([n.id.0, at.tx - offset.x, at.ty - offset.y]));
                    }
                    at = n.transform * at;
                    next = n.parent.and_then(|p| doc.get(p));
                }
                json!({ "a": "scroll", "at": list })
            }
            Action::SetVariable { .. } | Action::SetVariableMode { .. } | Action::Conditional { .. } => {
                self.notes.insert("Variables and conditions do nothing in the exported file.");
                return None;
            }
            Action::CheckForm => json!({ "a": "check" }),
            Action::MediaControl { .. } | Action::Animation { .. } => return None,
        })
    }

    /// The pictures of a smart transition from the frame that is being written.
    fn film(&mut self, to: NodeId, t: &Transition) -> Option<usize> {
        let to = screen_of(self.doc, to)?;
        let key = (self.here, to, format!("{t:?}"));
        if let Some(at) = self.by_film.get(&key) {
            return Some(*at);
        }
        if self.films.len() >= MAX_FILMS {
            self.notes.insert("Some smart animate transitions are a dissolve in the exported file, because there are many.");
            return None;
        }
        let steps = ((length(t) / 1000. * 30.).ceil() as usize).clamp(2, FILM_STEPS);
        let mut list = Vec::new();
        let done = preview::during(self.doc, self.here, to, t, steps, &mut |player| {
            let pixels = player.render(1.).ok_or_else(|| EditError::invalid("The frames could not be drawn."))?;
            list.push(jpeg(&pixels).ok_or_else(|| EditError::invalid("The frames could not be written."))?);
            Ok(())
        });
        done.ok()?;
        self.bytes += list.iter().map(String::len).sum::<usize>();
        self.films.push(list);
        self.by_film.insert(key, self.films.len() - 1);
        Some(self.films.len() - 1)
    }

    /// The layers as one picture, unless there is nothing to see.
    fn picture(&mut self, trees: &[Tree]) -> EditResult<Option<Value>> {
        let (doc, page) = drawing(self.doc, trees);
        let b = vds_export::render_bounds(&doc, page);
        // Whole units keep edges sharp.
        let (x, y) = (b.x.floor(), b.y.floor());
        let r = Rect::new(x, y, (b.x + b.w).ceil() - x, (b.y + b.h).ceil() - y);
        if !(r.w >= 1. && r.h >= 1. && r.w.is_finite() && r.h.is_finite()) {
            return Ok(None);
        }
        let most = (MAX_PICTURE / (r.w * r.h)).sqrt();
        let scale = self.scale.min(most).min(16_000. / r.w.max(r.h));
        if scale < self.scale {
            self.notes.insert("Very large frames are less sharp in the exported file.");
        }
        let (w, h) = ((r.w * scale).round().max(1.) as u32, (r.h * scale).round().max(1.) as u32);
        let failed = || EditError::invalid("A frame could not be drawn.");
        let mut pixels = Pixmap::new(w, h).ok_or_else(failed)?;
        vds_render::render_page(&doc, page, &vds_render::Viewport { offset: Vec2::new(r.x, r.y), zoom: scale, dpr: 1. }, &mut pixels);
        if pixels.data().as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            return Ok(None);
        }
        let png = pixels.encode_png().map_err(|_| failed())?;
        let hash: [u8; 32] = Sha256::digest(&png).into();
        let n = match self.known.get(&hash) {
            Some(n) => *n,
            None => {
                self.images.push(format!("data:image/png;base64,{}", STANDARD.encode(&png)));
                self.bytes += png.len() * 4 / 3;
                if self.bytes > MAX_BYTES {
                    return Err(EditError::invalid("This prototype is too large for one file. Choose a smaller scale."));
                }
                self.known.insert(hash, self.images.len() - 1);
                self.images.len() - 1
            }
        };
        Ok(Some(json!({ "k": "image", "n": n, "r": [r.x, r.y, r.w, r.h] })))
    }
}

fn blurs_behind(n: &vds_doc::Node) -> bool {
    n.effects.iter().any(|e| matches!(e, Effect::BackgroundBlur { visible: true, .. }) || matches!(e, Effect::Glass(g) if g.visible))
}

fn matrix(t: &Affine) -> [f32; 6] {
    [t.a, t.b, t.c, t.d, t.tx, t.ty]
}

fn motion(t: &Transition) -> Value {
    let way = crate::ops::prototype::direction_of(t.kind).map(|d| match d {
        Direction::Left => "left",
        Direction::Right => "right",
        Direction::Top => "top",
        Direction::Bottom => "bottom",
    });
    let kind = match t.kind {
        TransitionKind::Dissolve => "dissolve",
        TransitionKind::SmartAnimate => "smart",
        TransitionKind::MoveIn(_) => "movein",
        TransitionKind::MoveOut(_) => "moveout",
        TransitionKind::Push(_) => "push",
        TransitionKind::SlideIn(_) => "slidein",
        TransitionKind::SlideOut(_) => "slideout",
    };
    let curve = match super::control_points(&t.easing) {
        Some([a, b, c, d]) => format!("cubic-bezier({a},{b},{c},{d})"),
        None if t.easing == Easing::Linear => "linear".into(),
        None => {
            let steps: Vec<String> = (0..=40).map(|i| format!("{:.4}", ease(&t.easing, i as f32 / 40.))).collect();
            format!("linear({})", steps.join(","))
        }
    };
    json!({ "kind": kind, "way": way, "ms": length(t).round(), "ease": curve })
}

/// A document with only these layers on a clear page.
fn drawing(from: &Document, trees: &[Tree]) -> (Document, NodeId) {
    fn put(doc: &mut Document, t: &Tree, parent: NodeId) {
        let id = doc.alloc_id();
        stage::insert(doc, t.node.clone(), id, parent);
        t.kids.iter().for_each(|k| put(doc, k, id));
    }
    let mut doc = Document::new("Picture");
    doc.images = from.images.clone();
    let page = doc.add_page("Picture");
    if let Some(p) = doc.get_mut(page) {
        p.kind = NodeKind::Page { background: Color::TRANSPARENT };
    }
    trees.iter().for_each(|t| put(&mut doc, t, page));
    (doc, page)
}

fn jpeg(pixels: &Pixmap) -> Option<String> {
    let rgb: Vec<u8> = pixels.data().as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88);
    image::ImageEncoder::write_image(encoder, &rgb, pixels.width(), pixels.height(), image::ExtendedColorType::Rgb8).ok()?;
    Some(format!("data:image/jpeg;base64,{}", STANDARD.encode(out)))
}
