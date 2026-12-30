// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Layers between two states: what smart animate shows on the way.

use std::collections::{HashMap, VecDeque};

use vds_doc::{
    Affine, Color, Effect, GradientStop, LineHeight, Node, NodeId, NodeKind, Paint, PaintKind, Path, PathCmd, ProgressiveBlur, Stroke, TextStyle, Vec2,
};

/// Which layer of the document something on the stage stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Key {
    /// 0 is the frame, the others are the overlays above it.
    pub slot: u32,
    pub id: NodeId,
    pub part: Part,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Layer,
    /// The background of a frame that is larger than what shows of it.
    Fill,
    /// What dims the screen behind an overlay.
    Backdrop,
    /// Everything that leaves or arrives together.
    Out,
    In,
}

#[derive(Clone, Debug)]
pub(super) struct Tree {
    pub key: Key,
    /// 0 for what is there, more for what is on its way out.
    pub old: u32,
    /// Without its children, which are in `kids`.
    pub node: Box<Node>,
    pub kids: Vec<Tree>,
}

/// Layers that are fading out are dropped when the animation is interrupted this often.
const MAX_OLD: u32 = 3;

impl Tree {
    pub fn new(key: Key, node: Node) -> Self {
        Self { key, old: 0, node: Box::new(node), kids: Vec::new() }
    }

    fn aged(&self) -> Option<Self> {
        if self.old >= MAX_OLD {
            return None;
        }
        Some(Self { key: self.key, old: self.old + 1, node: self.node.clone(), kids: self.kids.iter().filter_map(Tree::aged).collect() })
    }

    /// The layer on its way out.
    pub fn leaving(&self, opacity: f32) -> Option<Self> {
        self.aged().map(|t| t.faded(opacity))
    }

    pub fn faded(mut self, opacity: f32) -> Self {
        self.node.opacity *= opacity.clamp(0., 1.);
        self
    }
}

fn mix(a: f32, b: f32, p: f32) -> f32 {
    a + (b - a) * p
}

fn mix_vec(a: Vec2, b: Vec2, p: f32) -> Vec2 {
    Vec2::new(mix(a.x, b.x, p), mix(a.y, b.y, p))
}

fn mix4(a: [f32; 4], b: [f32; 4], p: f32) -> [f32; 4] {
    std::array::from_fn(|i| mix(a[i], b[i], p).max(0.))
}

fn mix_color(a: Color, b: Color, p: f32) -> Color {
    let m = |a, b| mix(a, b, p).clamp(0., 1.);
    Color { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: m(a.a, b.a) }
}

/// What a layer is matched by. Text that nobody named goes by its words, as in the list of layers.
fn name_of(n: &Node) -> &str {
    match &n.kind {
        NodeKind::Text(t) if n.name == "Text" => t.content.trim(),
        _ => &n.name,
    }
}

/// The layers at `p` between two lists. The same layer matches itself, others match by name.
pub(super) fn blend(from: &[Tree], to: &[Tree], p: f32) -> Vec<Tree> {
    let mut by_name: HashMap<&str, VecDeque<usize>> = HashMap::new();
    let keys: HashMap<Key, usize> = from.iter().enumerate().filter(|(_, t)| t.old == 0).map(|(i, t)| (t.key, i)).collect();
    let mut pairs: Vec<Option<usize>> = to.iter().map(|t| keys.get(&t.key).copied()).collect();
    let mut taken = vec![false; from.len()];
    pairs.iter().flatten().for_each(|i| taken[*i] = true);
    for (i, t) in from.iter().enumerate().filter(|(i, t)| !taken[*i] && t.old == 0) {
        by_name.entry(name_of(&t.node)).or_default().push_back(i);
    }
    for (pair, t) in pairs.iter_mut().zip(to).filter(|(pair, _)| pair.is_none()) {
        *pair = by_name.get_mut(name_of(&t.node)).and_then(VecDeque::pop_front);
        pair.iter().for_each(|i| taken[*i] = true);
    }
    // A layer that leaves stays in front of the one it was in front of.
    let mut leaving: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    let mut below = None;
    for (i, taken) in taken.iter().enumerate() {
        match taken {
            true => below = Some(i),
            false => leaving.entry(below).or_default().push(i),
        }
    }
    let mut out = Vec::with_capacity(to.len());
    let mut leave = |after: Option<usize>, out: &mut Vec<Tree>| {
        out.extend(leaving.remove(&after).unwrap_or_default().into_iter().filter_map(|i| from[i].leaving(1. - p)));
    };
    leave(None, &mut out);
    for (pair, t) in pairs.iter().zip(to) {
        match pair {
            Some(i) => {
                between(&from[*i], t, p, &mut out);
                leave(Some(*i), &mut out);
            }
            None => out.push(t.clone().faded(p)),
        }
    }
    out
}

/// One layer that is in both states.
pub(super) fn between(a: &Tree, b: &Tree, p: f32, out: &mut Vec<Tree>) {
    if let Some(node) = mix_node(&a.node, &b.node, p) {
        out.push(Tree { key: b.key, old: 0, node, kids: blend(&a.kids, &b.kids, p) });
        return;
    }
    swap_over(a, b, p, out);
}

/// Two pictures that have no steps in between change places while they move together.
#[inline(never)]
fn swap_over(a: &Tree, b: &Tree, p: f32, out: &mut Vec<Tree>) {
    let (transform, size) = mix_place(&a.node, &b.node, p);
    let put = |t: &Tree| {
        let mut t = t.clone();
        t.node.transform = match (&t.node.kind, t.kids.is_empty()) {
            (NodeKind::Text(_), _) => transform,
            _ => {
                let s = |to: f32, own: f32| if own > 0. { to / own } else { 1. };
                transform * Affine::scale(s(size.x, t.node.size.x), s(size.y, t.node.size.y))
            }
        };
        t
    };
    out.extend(put(a).leaving(1. - p));
    out.push(put(b).faded(p));
}

/// The transform and the size on the way from one box to another, moving the middle in a straight line.
fn mix_place(a: &Node, b: &Node, p: f32) -> (Affine, Vec2) {
    let size = mix_vec(a.size, b.size, p);
    let size = Vec2::new(size.x.max(0.), size.y.max(0.));
    if a.transform == b.transform && a.size == b.size {
        return (a.transform, size);
    }
    let half = |s: Vec2| Vec2::new(s.x / 2., s.y / 2.);
    let center = mix_vec(a.transform.apply(half(a.size)), b.transform.apply(half(b.size)), p);
    let (ra, sa, ka) = parts(&a.transform);
    let (rb, sb, kb) = parts(&b.transform);
    let scale = mix_vec(sa, sb, p);
    let shape = Affine { c: mix(ka, kb, p), ..Affine::scale(scale.x, scale.y) };
    let mut t = Affine::rotate(mix_angle(ra, rb, p)) * shape;
    let at = t.apply(half(size));
    (t.tx, t.ty) = (center.x - at.x, center.y - at.y);
    (t, size)
}

/// Rotation, scale and shear of a transform.
fn parts(t: &Affine) -> (f32, Vec2, f32) {
    let r = t.b.atan2(t.a);
    let (sin, cos) = r.sin_cos();
    (r, Vec2::new(t.a.hypot(t.b), t.d * cos - t.c * sin), t.c * cos + t.d * sin)
}

/// The short way around, in radians.
fn mix_angle(a: f32, b: f32, p: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    a + ((b - a + PI).rem_euclid(TAU) - PI) * p
}

/// The layer at `p`, or `None` when there is nothing between the two.
#[inline(never)]
fn mix_node(a: &Node, b: &Node, p: f32) -> Option<Box<Node>> {
    let kind = mix_kind(&a.kind, &b.kind, p)?;
    let outline = |a: &Option<Vec<Path>>, b: &Option<Vec<Path>>| match (a, b) {
        (Some(a), Some(b)) => mix_paths(a, b, p).map(Some),
        (None, None) => Some(None),
        _ => None,
    };
    // Outlines from an imported file cannot be worked out again for these.
    let kept = matches!(kind, NodeKind::BooleanOp(_) | NodeKind::Vector { .. });
    let geometry = |a, b| match outline(a, b) {
        Some(g) => Some(g),
        None if kept => None,
        None => Some(None),
    };
    let (fill_geometry, stroke_geometry) = (geometry(&a.fill_geometry, &b.fill_geometry)?, geometry(&a.stroke_geometry, &b.stroke_geometry)?);
    let (transform, size) = mix_place(a, b, p);
    Some(Box::new(Node {
        kind,
        transform,
        size,
        fill_geometry,
        stroke_geometry,
        opacity: mix(a.opacity, b.opacity, p).clamp(0., 1.),
        corner_radii: mix4(a.corner_radii, b.corner_radii, p),
        corner_smoothing: mix(a.corner_smoothing, b.corner_smoothing, p).clamp(0., 1.),
        fills: mix_paints(&a.fills, &b.fills, p),
        stroke: mix_stroke(&a.stroke, &b.stroke, p),
        effects: mix_effects(&a.effects, &b.effects, p),
        ..b.clone()
    }))
}

fn mix_kind(a: &NodeKind, b: &NodeKind, p: f32) -> Option<NodeKind> {
    Some(match (a, b) {
        (a, b) if a == b => b.clone(),
        (NodeKind::Frame(a), NodeKind::Frame(b)) => {
            let mut f = b.clone();
            f.clips_content |= a.clips_content;
            NodeKind::Frame(f)
        }
        (NodeKind::Ellipse(a), NodeKind::Ellipse(b)) => NodeKind::Ellipse(vds_doc::ArcData {
            start: mix(a.start, b.start, p),
            end: mix(a.end, b.end, p),
            inner_radius: mix(a.inner_radius, b.inner_radius, p).clamp(0., 1.),
        }),
        (NodeKind::Star { count, inner_ratio: a }, NodeKind::Star { count: n, inner_ratio: b }) if count == n => {
            NodeKind::Star { count: *n, inner_ratio: mix(*a, *b, p).clamp(0., 1.) }
        }
        (NodeKind::Vector { paths: a, .. }, NodeKind::Vector { paths: b, .. }) => NodeKind::Vector { paths: mix_paths(a, b, p)?, network: None },
        (NodeKind::Text(a), NodeKind::Text(b)) => {
            let same = a.content == b.content && a.auto_resize == b.auto_resize && a.runs.len() == b.runs.len();
            if !same || a.lists != b.lists || a.runs.iter().zip(&b.runs).any(|(a, b)| (a.start, a.end) != (b.start, b.end)) {
                return None;
            }
            let mut t = b.clone();
            t.style = mix_style(&a.style, &b.style, p)?;
            for (r, a) in t.runs.iter_mut().zip(&a.runs) {
                r.style = mix_style(&a.style, &r.style, p)?;
            }
            NodeKind::Text(t)
        }
        _ => return None,
    })
}

fn mix_style(a: &TextStyle, b: &TextStyle, p: f32) -> Option<TextStyle> {
    let looks = |s: &TextStyle| (s.font_family.clone(), s.font_weight, s.italic, s.align_h, s.align_v, s.case, s.decoration);
    if looks(a) != looks(b) {
        return None;
    }
    let line_height = match (a.line_height, b.line_height) {
        (LineHeight::Pixels(a), LineHeight::Pixels(b)) => LineHeight::Pixels(mix(a, b, p).max(0.)),
        (LineHeight::Percent(a), LineHeight::Percent(b)) => LineHeight::Percent(mix(a, b, p).max(0.)),
        (a, b) if a == b => b,
        _ => return None,
    };
    Some(TextStyle {
        line_height,
        font_size: mix(a.font_size, b.font_size, p).max(0.1),
        letter_spacing: mix(a.letter_spacing, b.letter_spacing, p),
        paragraph_spacing: mix(a.paragraph_spacing, b.paragraph_spacing, p),
        fills: mix_paints(&a.fills, &b.fills, p),
        ..b.clone()
    })
}

fn mix_paths(a: &[Path], b: &[Path], p: f32) -> Option<Vec<Path>> {
    if a.len() != b.len() {
        return None;
    }
    let cmd = |a: &PathCmd, b: &PathCmd| {
        let m = |a: &Vec2, b: &Vec2| mix_vec(*a, *b, p);
        Some(match (a, b) {
            (PathCmd::MoveTo(a), PathCmd::MoveTo(b)) => PathCmd::MoveTo(m(a, b)),
            (PathCmd::LineTo(a), PathCmd::LineTo(b)) => PathCmd::LineTo(m(a, b)),
            (PathCmd::QuadTo(a, c), PathCmd::QuadTo(b, d)) => PathCmd::QuadTo(m(a, b), m(c, d)),
            (PathCmd::CubicTo(a, c, e), PathCmd::CubicTo(b, d, f)) => PathCmd::CubicTo(m(a, b), m(c, d), m(e, f)),
            (PathCmd::Close, PathCmd::Close) => PathCmd::Close,
            _ => return None,
        })
    };
    let path = |(a, b): (&Path, &Path)| {
        let same = a.cmds.len() == b.cmds.len() && a.fill_rule == b.fill_rule;
        let cmds = same.then(|| a.cmds.iter().zip(&b.cmds).map(|(a, b)| cmd(a, b)).collect::<Option<Vec<_>>>())??;
        Some(Path { cmds, fill_rule: b.fill_rule })
    };
    a.iter().zip(b).map(path).collect()
}

fn mix_stroke(a: &Stroke, b: &Stroke, p: f32) -> Stroke {
    let drawn = |s: &Stroke| s.paints.iter().any(|p| p.visible);
    let weight = |s: &Stroke| if drawn(s) { s.weight } else { 0. };
    let sides = |s: &Stroke| if drawn(s) { s.side_weights.unwrap_or([s.weight; 4]) } else { [0.; 4] };
    // A stroke that only one of the two has grows from nothing instead of fading as well.
    let paints = match (drawn(a), drawn(b)) {
        (true, false) => a.paints.clone(),
        (false, true) => b.paints.clone(),
        _ => mix_paints(&a.paints, &b.paints, p),
    };
    let look = if drawn(b) { b } else { a };
    Stroke {
        paints,
        weight: mix(weight(a), weight(b), p).max(0.),
        side_weights: (a.side_weights.is_some() || b.side_weights.is_some()).then(|| mix4(sides(a), sides(b), p)),
        dashes: match a.dashes.len() == b.dashes.len() {
            true => a.dashes.iter().zip(&b.dashes).map(|(a, b)| mix(*a, *b, p).max(0.)).collect(),
            false => look.dashes.clone(),
        },
        ..look.clone()
    }
}

/// Whether the paint covers all of what is below.
pub(super) fn is_opaque(paint: &Paint) -> bool {
    let solid = match &paint.kind {
        PaintKind::Solid(c) => c.a >= 1.,
        PaintKind::Image { .. } => false,
        PaintKind::LinearGradient { stops, .. }
        | PaintKind::RadialGradient { stops, .. }
        | PaintKind::AngularGradient { stops, .. }
        | PaintKind::DiamondGradient { stops, .. } => stops.iter().all(|s| s.color.a >= 1.),
    };
    solid && paint.visible && paint.opacity >= 1. && paint.blend == Default::default()
}

fn mix_paints(a: &[Paint], b: &[Paint], p: f32) -> Vec<Paint> {
    if a == b {
        return b.to_vec();
    }
    let fade = |paint: &Paint, by: f32| Paint { opacity: paint.opacity * by.clamp(0., 1.), ..paint.clone() };
    let (a, b): (Vec<&Paint>, Vec<&Paint>) = (a.iter().filter(|p| p.visible).collect(), b.iter().filter(|p| p.visible).collect());
    let mut out = Vec::new();
    for i in 0..a.len().max(b.len()) {
        match (a.get(i), b.get(i)) {
            (Some(a), Some(b)) => match mix_paint(a, b, p) {
                Some(paint) => out.push(paint),
                None => {
                    out.push(fade(a, if is_opaque(b) { 1. } else { 1. - p }));
                    out.push(fade(b, p));
                }
            },
            (Some(a), None) => out.push(fade(a, 1. - p)),
            (None, Some(b)) => out.push(fade(b, p)),
            (None, None) => {}
        }
    }
    out
}

fn mix_paint(a: &Paint, b: &Paint, p: f32) -> Option<Paint> {
    if a.blend != b.blend {
        return None;
    }
    let kind = match (&a.kind, &b.kind) {
        (PaintKind::Solid(a), PaintKind::Solid(b)) => PaintKind::Solid(mix_color(*a, *b, p)),
        // A plain colour is a gradient with equal stops.
        (PaintKind::Solid(c), _) => mix_gradient(&flat(&b.kind, *c)?, &b.kind, p)?,
        (_, PaintKind::Solid(c)) => mix_gradient(&a.kind, &flat(&a.kind, *c)?, p)?,
        (a, b) if a == b => b.clone(),
        (a, b) => mix_gradient(a, b, p)?,
    };
    Some(Paint { kind, opacity: mix(a.opacity, b.opacity, p).clamp(0., 1.), ..b.clone() })
}

fn flat(like: &PaintKind, c: Color) -> Option<PaintKind> {
    let mut kind = like.clone();
    match &mut kind {
        PaintKind::LinearGradient { stops, .. }
        | PaintKind::RadialGradient { stops, .. }
        | PaintKind::AngularGradient { stops, .. }
        | PaintKind::DiamondGradient { stops, .. } => stops.iter_mut().for_each(|s| s.color = c),
        _ => return None,
    }
    Some(kind)
}

fn mix_gradient(a: &PaintKind, b: &PaintKind, p: f32) -> Option<PaintKind> {
    let mut out = b.clone();
    let (ha, sa, hb, sb) = match (a, &mut out) {
        (PaintKind::LinearGradient { handles: ha, stops: sa }, PaintKind::LinearGradient { handles: hb, stops: sb })
        | (PaintKind::RadialGradient { handles: ha, stops: sa }, PaintKind::RadialGradient { handles: hb, stops: sb })
        | (PaintKind::AngularGradient { handles: ha, stops: sa }, PaintKind::AngularGradient { handles: hb, stops: sb })
        | (PaintKind::DiamondGradient { handles: ha, stops: sa }, PaintKind::DiamondGradient { handles: hb, stops: sb })
            if sa.len() == sb.len() =>
        {
            (ha, sa, hb, sb)
        }
        _ => return None,
    };
    for (h, a) in hb.iter_mut().zip(ha) {
        *h = mix_vec(*a, *h, p);
    }
    for (s, a) in sb.iter_mut().zip(sa) {
        *s = GradientStop { color: mix_color(a.color, s.color, p), pos: mix(a.pos, s.pos, p).clamp(0., 1.) };
    }
    Some(out)
}

fn mix_effects(a: &[Effect], b: &[Effect], p: f32) -> Vec<Effect> {
    if a == b {
        return b.to_vec();
    }
    let (a, b): (Vec<&Effect>, Vec<&Effect>) = (a.iter().filter(|e| shows(e)).collect(), b.iter().filter(|e| shows(e)).collect());
    let mut out = Vec::new();
    for i in 0..a.len().max(b.len()) {
        match (a.get(i), b.get(i)) {
            (Some(a), Some(b)) => match mix_effect(a, b, p) {
                Some(e) => out.push(e),
                None => {
                    out.extend(mix_effect(a, &nothing(a), p));
                    out.extend(mix_effect(&nothing(b), b, p));
                }
            },
            (Some(a), None) => out.extend(mix_effect(a, &nothing(a), p)),
            (None, Some(b)) => out.extend(mix_effect(&nothing(b), b, p)),
            (None, None) => {}
        }
    }
    out
}

fn shows(e: &Effect) -> bool {
    match e {
        Effect::DropShadow { visible, .. }
        | Effect::InnerShadow { visible, .. }
        | Effect::LayerBlur { visible, .. }
        | Effect::BackgroundBlur { visible, .. } => *visible,
        Effect::Noise(n) => n.visible,
        Effect::Texture(t) => t.visible,
        Effect::Glass(g) => g.visible,
    }
}

/// The effect turned down until it no longer shows.
fn nothing(e: &Effect) -> Effect {
    let mut e = e.clone();
    match &mut e {
        Effect::DropShadow { color, .. } | Effect::InnerShadow { color, .. } => color.a = 0.,
        Effect::LayerBlur { radius, progressive, .. } | Effect::BackgroundBlur { radius, progressive, .. } => {
            *radius = 0.;
            progressive.iter_mut().for_each(|p| p.start_radius = 0.);
        }
        Effect::Noise(n) => n.opacity = 0.,
        Effect::Texture(t) => t.radius = 0.,
        Effect::Glass(g) => {
            (g.light_intensity, g.refraction, g.depth, g.dispersion, g.frost) = (0., 0., 0., 0., 0.);
            (g.tint.a, g.adapt) = (0., 0.);
        }
    }
    e
}

fn mix_effect(a: &Effect, b: &Effect, p: f32) -> Option<Effect> {
    let m = |a: f32, b: f32| mix(a, b, p).max(0.);
    let mut out = b.clone();
    match (a, &mut out) {
        (Effect::DropShadow { color: ca, offset: oa, radius: ra, spread: sa, .. }, Effect::DropShadow { color, offset, radius, spread, .. })
        | (Effect::InnerShadow { color: ca, offset: oa, radius: ra, spread: sa, .. }, Effect::InnerShadow { color, offset, radius, spread, .. }) => {
            *color = mix_color(*ca, *color, p);
            *offset = mix_vec(*oa, *offset, p);
            (*radius, *spread) = (m(*ra, *radius), mix(*sa, *spread, p));
        }
        (Effect::LayerBlur { radius: ra, progressive: a, .. }, Effect::LayerBlur { radius, progressive: b, .. })
        | (Effect::BackgroundBlur { radius: ra, progressive: a, .. }, Effect::BackgroundBlur { radius, progressive: b, .. }) => {
            *b = mix_progressive((*a, *ra), (*b, *radius), p);
            *radius = m(*ra, *radius);
        }
        (Effect::Noise(a), Effect::Noise(b)) => {
            (b.opacity, b.density, b.size) = (m(a.opacity, b.opacity).min(1.), m(a.density, b.density).min(1.), m(a.size, b.size));
        }
        (Effect::Texture(a), Effect::Texture(b)) => (b.radius, b.size) = (m(a.radius, b.radius), m(a.size, b.size)),
        (Effect::Glass(a), Effect::Glass(b)) => {
            b.light_angle = mix_angle(a.light_angle.to_radians(), b.light_angle.to_radians(), p).to_degrees();
            b.light_intensity = m(a.light_intensity, b.light_intensity).min(1.);
            b.refraction = m(a.refraction, b.refraction).min(1.);
            b.dispersion = m(a.dispersion, b.dispersion).min(1.);
            b.splay = m(a.splay, b.splay).min(1.);
            b.tint = mix_color(a.tint, b.tint, p);
            b.adapt = m(a.adapt, b.adapt).min(1.);
            (b.depth, b.frost) = (m(a.depth, b.depth), m(a.frost, b.frost));
        }
        _ => return None,
    }
    Some(out)
}

/// Where a blur grows, on the way from one to another. An even blur has its radius at both points.
fn mix_progressive(a: (Option<ProgressiveBlur>, f32), b: (Option<ProgressiveBlur>, f32), p: f32) -> Option<ProgressiveBlur> {
    let like = b.0.or(a.0)?;
    let full = |(own, radius): (Option<ProgressiveBlur>, f32)| own.unwrap_or(ProgressiveBlur { start_radius: radius, ..like });
    let (a, b) = (full(a), full(b));
    Some(ProgressiveBlur { start: mix_vec(a.start, b.start, p), end: mix_vec(a.end, b.end, p), start_radius: mix(a.start_radius, b.start_radius, p).max(0.) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::{FillRule, Rect};

    fn tree(id: u64, name: &str, node: Node) -> Tree {
        let key = Key { slot: 0, id: NodeId(id), part: Part::Layer };
        Tree::new(key, Node { name: name.into(), ..node })
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Node {
        Node::rectangle(NodeId(0), Rect::new(x, y, w, h))
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn place_size_and_look_are_in_the_middle_halfway() {
        let a = Node { corner_radii: [0.; 4], opacity: 1., fills: vec![Paint::solid(Color::BLACK)], ..rect(0., 0., 10., 10.) };
        let b = Node { corner_radii: [8.; 4], opacity: 0.5, fills: vec![Paint::solid(Color::WHITE)], ..rect(100., 50., 30., 20.) };
        let out = blend(&[tree(1, "a", a)], &[tree(2, "a", b)], 0.5);
        let n = &out[0].node;
        assert_eq!(out.len(), 1);
        assert_eq!((n.transform.translation(), n.size), (Vec2::new(50., 25.), Vec2::new(20., 15.)));
        assert_eq!((n.corner_radii, n.opacity), ([4.; 4], 0.75));
        assert_eq!(n.fills, [Paint::solid(Color { r: 0.5, g: 0.5, b: 0.5, a: 1. })]);
    }

    #[test]
    fn a_turn_takes_the_short_way_around_the_middle() {
        let turned = |deg: f32| {
            let r = Affine::rotate(deg.to_radians());
            let c = r.apply(Vec2::new(10., 10.));
            Node { transform: Affine { tx: 50. - c.x, ty: 50. - c.y, ..r }, ..rect(0., 0., 20., 20.) }
        };
        let out = blend(&[tree(1, "a", turned(170.))], &[tree(2, "a", turned(-170.))], 0.5);
        let t = out[0].node.transform;
        assert!(close(t.rotation_rad().to_degrees().abs(), 180.), "{t:?}");
        let mid = t.apply(Vec2::new(10., 10.));
        assert!(close(mid.x, 50.) && close(mid.y, 50.));
        // Flipped layers pass through a line and end up right.
        let flipped = Node { transform: Affine { tx: 20., ..Affine::scale(-1., 1.) }, ..rect(0., 0., 20., 20.) };
        let (t, _) = mix_place(&rect(0., 0., 20., 20.), &flipped, 1.);
        let p = t.apply(Vec2::new(5., 0.));
        assert!(close(p.x, 15.) && close(p.y, 0.), "{p:?}");
    }

    #[test]
    fn gradients_with_equal_stops_and_colours_mix() {
        let stop = |pos, color| GradientStop { pos, color };
        let gradient = |c, end| Paint {
            kind: PaintKind::LinearGradient { handles: [Vec2::ZERO, Vec2::new(end, 0.), Vec2::new(0., 1.)], stops: vec![stop(0., c), stop(1., Color::BLACK)] },
            ..Paint::solid(c)
        };
        let of = |a, b| mix_paints(&[a], &[b], 0.5);
        let mid = of(gradient(Color::BLACK, 0.), gradient(Color::WHITE, 1.));
        let [Paint { kind: PaintKind::LinearGradient { handles, stops }, .. }] = &mid[..] else { panic!("{mid:?}") };
        assert_eq!((handles[1].x, stops[0].color.r), (0.5, 0.5));
        let mid = of(Paint::solid(Color::WHITE), gradient(Color::BLACK, 1.));
        let [Paint { kind: PaintKind::LinearGradient { stops, .. }, .. }] = &mid[..] else { panic!("{mid:?}") };
        assert_eq!((stops[0].color.r, stops[1].color.r), (0.5, 0.5));
        let mut more = gradient(Color::BLACK, 1.);
        if let PaintKind::LinearGradient { stops, .. } = &mut more.kind {
            stops.push(stop(0.5, Color::WHITE));
        }
        let mid = of(gradient(Color::BLACK, 1.), more);
        assert_eq!(mid.iter().map(|p| p.opacity).collect::<Vec<_>>(), [1., 0.5]);
        assert_eq!(mix_paints(&[], &[Paint::solid(Color::BLACK)], 0.25)[0].opacity, 0.25);
    }

    #[test]
    fn effects_mix_and_come_out_of_nothing() {
        let glass = |frost, angle| {
            Effect::Glass(vds_doc::GlassEffect {
                light_angle: angle,
                light_intensity: 1.,
                refraction: 0.5,
                depth: 20.,
                dispersion: 0.,
                frost,
                splay: frost / 40.,
                visible: true,
                ..Default::default()
            })
        };
        let mid = mix_effects(&[glass(10., 350.)], &[glass(20., 10.)], 0.5);
        let Effect::Glass(g) = &mid[0] else { panic!() };
        assert!(close(g.frost, 15.) && close(g.splay, 0.375) && close(g.light_angle.rem_euclid(360.).min(360. - g.light_angle.rem_euclid(360.)), 0.), "{g:?}");
        let mid = mix_effects(&[], &[glass(20., 0.)], 0.5);
        let Effect::Glass(g) = &mid[0] else { panic!() };
        assert_eq!((g.frost, g.depth, g.refraction), (10., 10., 0.25));
        let blur = Effect::LayerBlur { radius: 8., visible: true, progressive: None };
        let shadow = Effect::DropShadow { color: Color::BLACK, offset: Vec2::new(0., 4.), radius: 4., spread: 0., visible: true, show_behind: false };
        let mid = mix_effects(&[blur], &[shadow], 0.25);
        assert!(matches!(mid[..], [Effect::LayerBlur { radius: 6., .. }, Effect::DropShadow { color: Color { a: 0.25, .. }, .. }]), "{mid:?}");
    }

    #[test]
    fn an_even_blur_becomes_a_progressive_one() {
        let blur = |radius, progressive| Effect::BackgroundBlur { radius, visible: true, progressive };
        let down = |start_radius| Some(ProgressiveBlur { start_radius, ..ProgressiveBlur::DOWN });
        let of = |a, b, p| mix_effects(&[a], &[b], p).remove(0);
        assert_eq!(of(blur(8., None), blur(16., down(0.)), 0.5), blur(12., down(4.)));
        assert_eq!(of(blur(16., down(0.)), blur(8., None), 0.5), blur(12., down(4.)));
        assert_eq!(of(blur(16., down(0.)), blur(8., None), 1.), blur(8., down(8.)));
        let up = ProgressiveBlur { start: Vec2::new(0.5, 1.), end: Vec2::new(0.5, 0.), start_radius: 0. };
        assert_eq!(
            of(blur(4., down(2.)), blur(4., Some(up)), 0.25),
            blur(4., Some(ProgressiveBlur { start: Vec2::new(0.5, 0.25), end: Vec2::new(0.5, 0.75), start_radius: 1.5 }))
        );
        assert_eq!(mix_effects(&[], &[blur(8., down(4.))], 0.5), [blur(4., down(2.))]);
    }

    #[test]
    fn texts_grow_or_change_places() {
        let text = |s: &str, size| Node::text(NodeId(0), Rect::new(0., 0., 50., 20.), s, TextStyle { font_size: size, ..Default::default() });
        let out = blend(&[tree(1, "t", text("Hi", 10.))], &[tree(2, "t", text("Hi", 20.))], 0.5);
        let NodeKind::Text(t) = &out[0].node.kind else { panic!() };
        assert_eq!((out.len(), t.style.font_size), (1, 15.));
        let out = blend(&[tree(1, "t", text("Hi", 10.))], &[tree(2, "t", text("Ho", 10.))], 0.25);
        assert_eq!(out.iter().map(|t| (t.old, t.node.opacity)).collect::<Vec<_>>(), [(1, 0.75), (0, 0.25)]);
    }

    #[test]
    fn shapes_with_the_same_points_morph() {
        let shape = |x| {
            let path = Path { cmds: vec![PathCmd::MoveTo(Vec2::ZERO), PathCmd::LineTo(Vec2::new(x, 0.))], fill_rule: FillRule::NonZero };
            Node { kind: NodeKind::Vector { paths: vec![path], network: None }, ..rect(0., 0., 10., 10.) }
        };
        let out = blend(&[tree(1, "v", shape(0.))], &[tree(2, "v", shape(10.))], 0.5);
        let NodeKind::Vector { paths, .. } = &out[0].node.kind else { panic!() };
        assert_eq!(paths[0].cmds[1], PathCmd::LineTo(Vec2::new(5., 0.)));
        let ellipse = Node { kind: NodeKind::Ellipse(Default::default()), ..rect(0., 0., 20., 20.) };
        let out = blend(&[tree(1, "v", shape(0.))], &[tree(2, "v", ellipse)], 0.5);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].node.transform.a, out[1].node.transform.a), (1.5, 0.75));
    }

    #[test]
    fn layers_match_by_name_and_place_in_the_tree() {
        let node = || rect(0., 0., 10., 10.);
        let mut a = tree(1, "root", node());
        a.kids = vec![tree(2, "x", node()), tree(3, "x", node()), tree(4, "gone", node())];
        let mut b = tree(9, "root", node());
        b.kids = vec![tree(8, "new", node()), tree(7, "x", rect(10., 0., 10., 10.)), tree(3, "renamed", rect(20., 0., 10., 10.))];
        let out = blend(&[a], &[b], 0.5);
        let kids: Vec<_> = out[0].kids.iter().map(|t| (t.key.id.0, t.old, t.node.opacity, t.node.transform.tx)).collect();
        // The layer that stays the same one matches although its name changed, and "gone" stays above it.
        assert_eq!(kids, [(8, 0, 0.5, 0.), (7, 0, 1., 5.), (3, 0, 1., 10.), (4, 1, 0.5, 0.)]);
        // Interrupted over and over, the remains do not pile up.
        let mut state = vec![tree(1, "a", node())];
        for i in 0..20 {
            state = blend(&state, &[tree(i + 2, &format!("n{i}"), node())], 0.1);
        }
        assert!(state.len() <= 1 + MAX_OLD as usize, "{}", state.len());
    }

    #[test]
    fn text_without_a_name_matches_by_its_words() {
        let text = |id, words: &str, x: f32| {
            let mut n = Node::new(NodeId(0), NodeKind::Text(vds_doc::TextProps { content: words.into(), ..Default::default() }));
            n.transform = Affine::translate(x, 0.);
            tree(id, "Text", n)
        };
        let out = blend(&[text(1, "Your walks", 0.), text(2, "River loop", 100.)], &[text(3, "River loop", 200.)], 0.5);
        let list: Vec<_> = out.iter().map(|t| (t.key.id.0, t.old, t.node.transform.tx)).collect();
        assert_eq!(list, [(1, 1, 0.), (3, 0, 150.)]);
    }

    #[test]
    fn going_past_the_end_stays_sound() {
        let a = Node { corner_radii: [8.; 4], ..rect(0., 0., 20., 20.) };
        let b = Node { opacity: 0.9, ..rect(0., 0., 1., 1.) };
        for p in [-0.5, 1.5] {
            let n = blend(&[tree(1, "a", a.clone())], &[tree(2, "a", b.clone())], p).remove(0).node;
            assert!(n.size.x >= 0. && n.corner_radii[0] >= 0. && (0. ..=1.).contains(&n.opacity));
        }
    }
}
