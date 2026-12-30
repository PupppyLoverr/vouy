//! The animation of a layer as CSS keyframes, for a page where the layer already has its own CSS.

use std::collections::BTreeSet;
use std::fmt::Write;

use vds_doc::motion::{AnimProperty, ClipRepeat, Ease, EvaluatedNode, base_position, base_rotation_deg, evaluate_node};
use vds_doc::{Document, Node, NodeId};
use vds_export::css_for;

/// Moments a second that are looked at when a curve can not be written as it is.
const SAMPLES: f32 = 30.;
const MAX_STEPS: usize = 2400;

/// Things that CSS animates apart from each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Move,
    Turn,
    Scale,
    Fade,
    Size,
    Round,
    Fill,
    Edge,
}

impl Part {
    const ALL: [Part; 8] = [Part::Move, Part::Turn, Part::Scale, Part::Fade, Part::Size, Part::Round, Part::Fill, Part::Edge];
    /// What also works on a group of an SVG file.
    pub(super) const PLAIN: [Part; 4] = [Part::Move, Part::Turn, Part::Scale, Part::Fade];

    fn name(self) -> &'static str {
        match self {
            Part::Move => "move",
            Part::Turn => "turn",
            Part::Scale => "scale",
            Part::Fade => "fade",
            Part::Size => "size",
            Part::Round => "round",
            Part::Fill => "fill",
            Part::Edge => "edge",
        }
    }

    pub(super) fn of(p: AnimProperty) -> Part {
        use AnimProperty as P;
        match p {
            P::Position => Part::Move,
            P::Rotation => Part::Turn,
            P::Scale => Part::Scale,
            P::Opacity => Part::Fade,
            P::Width | P::Height => Part::Size,
            P::CornerRadius => Part::Round,
            P::FillColor => Part::Fill,
            P::StrokeColor | P::StrokeWeight | P::ShadowX | P::ShadowY | P::ShadowBlur | P::ShadowColor | P::BlurRadius => Part::Edge,
        }
    }
}

struct Frame {
    /// From 0 to 1.
    at: f32,
    css: String,
    ease: Option<String>,
}

struct Animation {
    part: Part,
    length: f32,
    delay: f32,
    count: String,
    back: bool,
    /// The fill mode.
    keeps: &'static str,
    frames: Vec<Frame>,
}

/// CSS that plays the animation of the layer `id` on the elements with the class `class`: its `animation`
/// and the keyframes for it. `None` when the layer has no animation.
pub fn motion_css(doc: &Document, id: NodeId, class: &str) -> Option<String> {
    css_of(doc, id, class, &Part::ALL)
}

pub(super) fn css_of(doc: &Document, id: NodeId, class: &str, parts: &[Part]) -> Option<String> {
    written(doc, id, class, parts, None)
}

/// What a page that follows the width of the window needs to know.
pub(crate) struct OnSite<'a> {
    /// Starts the names of the keyframes.
    pub name: &'a str,
    /// Whether the page gives the layer a width and a height by itself.
    pub sized: [bool; 2],
}

/// The same for a website. An animation that ends as the layer is drawn gives the layer back to its own CSS.
pub(crate) fn site_motion_css(doc: &Document, id: NodeId, class: &str, on: &OnSite) -> Option<String> {
    written(doc, id, class, &Part::ALL, Some(on))
}

fn written(doc: &Document, id: NodeId, class: &str, parts: &[Part], site: Option<&OnSite>) -> Option<String> {
    let n = doc.get(id)?;
    let class: String = class.trim_start_matches('.').chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let class = if class.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') { class } else { format!("m-{class}") };
    let timeline = doc.page_of(id).map(|p| doc.timeline(p)).unwrap_or_default();
    let mut look = Look::new(doc, n);
    let made = parts.iter().filter_map(|part| animation(n, *part, timeline.duration_ms.max(1) as f32, timeline.looping, &mut look));
    let mut all: Vec<Animation> = made.collect();
    if let Some(on) = site {
        // The files of pictures have other names there.
        all.retain(|a| !a.frames.iter().any(|f| f.css.contains("/assets/")));
        all.iter_mut().for_each(|a| for_site(a, doc, n, on, &mut look));
    }
    let name = site.map_or(class.as_str(), |s| s.name);
    if all.is_empty() {
        return None;
    }
    let mut out = format!(".{class} {{\n  animation:\n");
    for (i, a) in all.iter().enumerate() {
        let way = if a.back { " alternate" } else { "" };
        let end = if i + 1 == all.len() { ";" } else { "," };
        let _ = writeln!(out, "    {name}-{} {} linear {} {}{way} {}{end}", a.part.name(), seconds(a.length), seconds(a.delay), a.count, a.keeps);
    }
    out.push_str("}\n");
    for a in &all {
        let _ = writeln!(out, "@keyframes {name}-{} {{", a.part.name());
        for f in &a.frames {
            let ease = f.ease.as_ref().map(|e| format!(" animation-timing-function: {e};")).unwrap_or_default();
            let _ = writeln!(out, "  {}% {{ {}{ease} }}", short(f.at * 100., 2), f.css);
        }
        out.push_str("}\n");
    }
    let _ = write!(out, "@media (prefers-reduced-motion: reduce) {{\n  .{class} {{ animation: none; }}\n}}\n");
    Some(out)
}

/// A number with at most `digits` digits after the point.
fn short(v: f32, digits: usize) -> String {
    let s = format!("{v:.digits$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.into() }
}

fn seconds(ms: f32) -> String {
    format!("{}s", short(ms / 1000., 3))
}

/// The easing as CSS writes it.
pub fn ease_css(e: Ease) -> String {
    match e {
        Ease::Hold => "steps(1, end)".into(),
        Ease::Linear => "linear".into(),
        Ease::EaseIn => "ease-in".into(),
        Ease::EaseOut => "ease-out".into(),
        Ease::EaseInOut => "ease-in-out".into(),
        e => match e.control_points() {
            Some(c) => format!("cubic-bezier({})", c.map(|v| short(v, 3)).join(", ")),
            None => {
                let points: Vec<(f32, Vec<f32>)> = (0..=60).map(|i| i as f32 / 60.).map(|t| (t, vec![e.ease(t)])).collect();
                let kept = thin(&points, 0.004);
                let all: Vec<String> = kept.iter().map(|i| format!("{} {}%", short(points[*i].1[0], 3), short(points[*i].0 * 100., 1))).collect();
                format!("linear({})", all.join(", "))
            }
        },
    }
}

/// The curves that can be written down as they are: from, to, the easing between them.
struct Span {
    from: f32,
    to: f32,
    ease: Ease,
}

fn animation(n: &Node, part: Part, page: f32, looping: bool, look: &mut Look) -> Option<Animation> {
    let tracks: Vec<_> = n.motion.tracks.iter().filter(|t| t.visible && !t.is_empty() && Part::of(t.property) == part).collect();
    let clips: Vec<_> = n.motion.clips.iter().filter(|c| c.visible && c.kind.properties().iter().any(|p| Part::of(*p) == part)).collect();
    if tracks.is_empty() && clips.is_empty() {
        return None;
    }
    if let ([], [c]) = (tracks.as_slice(), clips.as_slice()) {
        let (length, delay) = (c.duration_ms.max(1) as f32, c.delay_ms as f32);
        let fits = delay == 0. && (page / length / if c.yoyo { 2. } else { 1. }).fract() == 0. && c.repeat == ClipRepeat::Infinite;
        if !looping || fits {
            let count = match c.repeat {
                ClipRepeat::Infinite => "infinite".to_string(),
                ClipRepeat::Once => "1".into(),
                ClipRepeat::Times(n) => n.max(1).to_string(),
            };
            let first = Frame { at: 0., css: look.at(n, part, delay), ease: Some(ease_css(c.easing)) };
            // Just before the end of the first round, where a repeated clip has not started again.
            let mut once = n.clone();
            once.motion.clips.iter_mut().for_each(|c| c.repeat = ClipRepeat::Once);
            let last = Frame { at: 1., css: look.at(&once, part, delay + length), ease: None };
            return Some(Animation { part, length, delay, count, back: c.yoyo, keeps: "both", frames: vec![first, last] });
        }
    }
    let mut spans = Vec::new();
    let mut plain = tracks.len() + clips.len() == 1;
    let (mut start, mut end) = (f32::MAX, 0f32);
    let mut endless = false;
    for t in &tracks {
        start = start.min(t.start_ms().unwrap_or(0) as f32);
        end = end.max(t.end_ms().unwrap_or(0) as f32);
        spans.extend(t.keys.windows(2).map(|k| Span { from: k[0].time_ms as f32, to: k[1].time_ms as f32, ease: k[0].easing }));
    }
    for c in &clips {
        start = start.min(c.delay_ms as f32);
        end = end.max(c.end_ms(page as u32) as f32);
        endless |= c.repeat == ClipRepeat::Infinite;
        plain &= c.repeat == ClipRepeat::Once;
        spans.push(Span { from: c.delay_ms as f32, to: (c.delay_ms + c.duration_ms) as f32, ease: c.easing });
    }
    if looping || endless {
        plain &= end <= page;
        (start, end) = (0., page);
    }
    let length = (end - start).max(1.);
    let frames = if plain { exact(n, part, &spans, start, length, look) } else { sampled(n, part, &spans, start, length, look) };
    if frames.windows(2).all(|f| f[0].css == f[1].css) {
        return frames.into_iter().next().filter(|f| !f.css.is_empty()).map(|f| {
            let css = f.css.clone();
            let rest = Frame { at: 1., css, ease: None };
            Animation { part, length, delay: 0., count: "1".into(), back: false, keeps: "both", frames: vec![Frame { ease: None, ..f }, rest] }
        });
    }
    let count = if looping || endless { "infinite" } else { "1" };
    Some(Animation { part, length, delay: start, count: count.into(), back: false, keeps: "both", frames })
}

fn for_site(a: &mut Animation, doc: &Document, n: &Node, on: &OnSite, look: &mut Look) {
    let rest = look.at_rest(n, a.part);
    let first_is_last = a.back && a.count.parse::<u32>().is_ok_and(|c| c % 2 == 0);
    let end = if first_is_last { a.frames.first() } else { a.frames.last() };
    if a.count != "infinite" && end.is_some_and(|f| f.css == rest) {
        a.keeps = "backwards";
    }
    match a.part {
        Part::Move | Part::Turn | Part::Scale | Part::Fade => {}
        Part::Size => {
            let last = a.frames.len().saturating_sub(1);
            let moves = [AnimProperty::Width, AnimProperty::Height].map(|p| n.motion.animates(p));
            for (i, f) in a.frames.iter_mut().enumerate() {
                let kept = f.css.split_inclusive(';').map(str::trim).filter(|d| {
                    let side = usize::from(d.starts_with("height"));
                    // Without a value here the browser goes to the size that the page gives.
                    moves[side] && !(on.sized[side] && (i == 0 || i == last) && rest.contains(d))
                });
                f.css = kept.collect::<Vec<_>>().join(" ");
            }
            a.frames.retain(|f| !f.css.is_empty() || f.ease.is_some());
        }
        part => {
            // What the layer looks like follows its variables.
            let own = pick(&css_for(doc, n.id), part);
            a.frames.iter_mut().filter(|f| f.css == rest).for_each(|f| f.css.clone_from(&own));
        }
    }
}

fn exact(n: &Node, part: Part, spans: &[Span], start: f32, length: f32, look: &mut Look) -> Vec<Frame> {
    let mut out: Vec<Frame> = Vec::new();
    if spans.first().is_none_or(|s| s.from > start) {
        out.push(Frame { at: 0., css: look.at(n, part, start), ease: None });
    }
    for s in spans {
        out.push(Frame { at: (s.from - start) / length, css: look.at(n, part, s.from), ease: (s.ease != Ease::Linear).then(|| ease_css(s.ease)) });
    }
    if let Some(last) = spans.last() {
        out.push(Frame { at: (last.to - start) / length, css: look.at(n, part, last.to), ease: None });
    }
    if out.last().is_some_and(|f| f.at < 1.) {
        out.push(Frame { at: 1., css: look.at(n, part, start + length), ease: None });
    }
    out
}

fn sampled(n: &Node, part: Part, spans: &[Span], start: f32, length: f32, look: &mut Look) -> Vec<Frame> {
    let steps = ((length / 1000. * SAMPLES).ceil() as usize).clamp(1, MAX_STEPS);
    let mut times: BTreeSet<u32> = (0..=steps).map(|i| (start + length * i as f32 / steps as f32).round() as u32).collect();
    let edges = spans.iter().flat_map(|s| [s.from, s.to]).filter(|t| (start..=start + length).contains(t)).map(|t| t as u32);
    times.extend(edges);
    // The last moment is the one before a repeated curve starts again.
    let points: Vec<(f32, Vec<f32>)> = times.iter().map(|t| (*t as f32, numbers(&evaluate_node(n, *t as f32), part))).collect();
    let slack = match part {
        Part::Move | Part::Size | Part::Edge => 0.15,
        Part::Turn => 0.2,
        _ => 0.004,
    };
    let kept = thin(&points, slack);
    kept.into_iter().map(|i| Frame { at: (points[i].0 - start) / length, css: look.at(n, part, points[i].0), ease: None }).collect()
}

/// The numbers of a part, to see which moments are on a straight line.
fn numbers(ev: &EvaluatedNode, part: Part) -> Vec<f32> {
    use vds_doc::motion::AnimValue;
    let mut out = Vec::new();
    for p in AnimProperty::ALL.into_iter().filter(|p| Part::of(*p) == part) {
        match ev.get(p) {
            Some(AnimValue::Scalar(v)) => out.push(v),
            Some(AnimValue::Vec2(v)) => out.extend([v.x, v.y]),
            // An edge has lengths next to colors.
            Some(AnimValue::Color(c)) => out.extend([c.r, c.g, c.b, c.a].map(|v| if part == Part::Edge { v * 40. } else { v })),
            None => {}
        }
    }
    out
}

/// The points that a line through all of them needs, so that no other one is further than `slack` from it.
fn thin(points: &[(f32, Vec<f32>)], slack: f32) -> Vec<usize> {
    let mut keep = BTreeSet::from([0, points.len().saturating_sub(1)]);
    let mut open = vec![(0, points.len().saturating_sub(1))];
    while let Some((a, b)) = open.pop() {
        let far = |i: usize| {
            let k = (points[i].0 - points[a].0) / (points[b].0 - points[a].0).max(1e-6);
            points[i].1.iter().zip(&points[a].1).zip(&points[b].1).map(|((v, x), y)| (v - (x + (y - x) * k)).abs()).fold(0f32, f32::max)
        };
        if let Some((i, d)) = (a + 1..b).map(|i| (i, far(i))).max_by(|x, y| x.1.total_cmp(&y.1))
            && d > slack
        {
            keep.insert(i);
            open.extend([(a, i), (i, b)]);
        }
    }
    keep.into_iter().collect()
}

/// Writes how a layer looks at one moment.
struct Look {
    base: Node,
    /// The layer and what holds it, to ask for its CSS.
    scratch: Document,
}

impl Look {
    fn new(doc: &Document, n: &Node) -> Self {
        Self { base: n.clone(), scratch: small_copy(doc, n.id) }
    }

    fn at(&mut self, n: &Node, part: Part, t: f32) -> String {
        let ev = evaluate_node(n, t);
        match part {
            Part::Move => {
                let (p, b) = (ev.position.unwrap_or(base_position(n)), base_position(n));
                format!("translate: {}px {}px;", short(p.x - b.x, 2), short(p.y - b.y, 2))
            }
            Part::Turn => format!("rotate: {}deg;", short(base_rotation_deg(n) - ev.rotation.unwrap_or(base_rotation_deg(n)), 2)),
            Part::Scale => {
                let s = ev.scale.unwrap_or(vds_doc::Vec2::new(1., 1.));
                if s.x == s.y { format!("scale: {};", short(s.x, 4)) } else { format!("scale: {} {};", short(s.x, 4), short(s.y, 4)) }
            }
            Part::Fade => format!("opacity: {};", short(ev.opacity.unwrap_or(n.opacity), 3)),
            _ => self.rules(&ev, part),
        }
    }

    /// How the layer looks when nothing plays.
    fn at_rest(&mut self, n: &Node, part: Part) -> String {
        match part {
            Part::Move => "translate: 0px 0px;".into(),
            Part::Turn => "rotate: 0deg;".into(),
            Part::Scale => "scale: 1;".into(),
            Part::Fade => format!("opacity: {};", short(n.opacity, 3)),
            _ => self.rules(&EvaluatedNode::default(), part),
        }
    }

    /// The rules that the CSS of the layer has for this part, with the values of the moment.
    fn rules(&mut self, ev: &EvaluatedNode, part: Part) -> String {
        let mut only = EvaluatedNode::default();
        for p in AnimProperty::ALL.into_iter().filter(|p| Part::of(*p) == part) {
            if let Some(v) = ev.get(p) {
                only.set(p, v);
            }
        }
        let mut now = self.base.clone();
        now.style_refs = Default::default();
        now.variables = Default::default();
        only.apply_to(&self.base, &mut now);
        let id = now.id;
        self.scratch.nodes.insert(id, now);
        pick(&css_for(&self.scratch, id), part)
    }
}

/// The rules of a layer that belong to a part.
fn pick(css: &str, part: Part) -> String {
    let wanted: &[&str] = match part {
        Part::Size => &["width", "height"],
        Part::Round => &["border-radius"],
        Part::Fill => &["background", "color"],
        _ => &[
            "border",
            "border-top",
            "border-color",
            "border-width",
            "outline",
            "box-shadow",
            "text-shadow",
            "filter",
            "-webkit-text-stroke-width",
            "-webkit-text-stroke-color",
        ],
    };
    let rules: Vec<&str> = css.lines().filter(|l| l.split_once(':').is_some_and(|(k, _)| wanted.contains(&k.trim()))).map(str::trim).collect();
    rules.join(" ")
}

/// The layer and what holds it, without anything else.
fn small_copy(doc: &Document, id: NodeId) -> Document {
    let mut out = Document::new("");
    let mut at = Some(id);
    while let Some(n) = at.and_then(|id| doc.get(id)) {
        out.nodes.insert(n.id, n.clone());
        at = n.parent;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::motion::{AnimValue, find_preset};
    use vds_doc::{Color, NodeKind, Paint, Rect, Vec2};

    fn layer() -> (Document, NodeId) {
        let mut doc = Document::new("t");
        let page = doc.add_page("P");
        let id = doc.alloc_id();
        let mut n = Node::rectangle(id, Rect::new(10., 20., 100., 50.));
        n.fills = vec![Paint::solid(Color::rgb(255, 0, 0))];
        n.parent = Some(page);
        doc.nodes.insert(id, n);
        doc.get_mut(page).unwrap().children.push(id);
        (doc, id)
    }

    fn css(doc: &Document, id: NodeId) -> String {
        motion_css(doc, id, "card").unwrap()
    }

    #[test]
    fn a_still_layer_has_none() {
        let (doc, id) = layer();
        assert_eq!(motion_css(&doc, id, "card"), None);
        assert!(matches!(doc.get(id).unwrap().kind, NodeKind::Rectangle));
    }

    #[test]
    fn a_preset_is_one_animation_for_each_clip() {
        let (mut doc, id) = layer();
        doc.get_mut(id).unwrap().motion.clips = find_preset("Rise").unwrap().instantiate(200, 0);
        let s = css(&doc, id);
        assert!(s.contains("card-move 0.8s linear 0.2s 1 both,"), "{s}");
        assert!(s.contains("0% { translate: 0px 60px; animation-timing-function: ease-out; }"), "{s}");
        assert!(s.contains("100% { translate: 0px 0px; }") && s.contains("0% { opacity: 0;"), "{s}");
        doc.get_mut(id).unwrap().motion.clips = find_preset("Spin").unwrap().instantiate(0, 0);
        let s = css(&doc, id);
        assert!(s.contains("card-turn 1s linear 0s infinite both") && s.contains("100% { rotate: 360deg; }"), "{s}");
        doc.get_mut(id).unwrap().motion.clips = find_preset("Float").unwrap().instantiate(0, 0);
        assert!(css(&doc, id).contains("infinite alternate both"));
    }

    #[test]
    fn keyframes_keep_their_curves() {
        let (mut doc, id) = layer();
        let m = &mut doc.get_mut(id).unwrap().motion;
        let t = m.ensure_track(AnimProperty::Position);
        t.set_key(100, AnimValue::Vec2(Vec2::new(10., 20.)), Some(Ease::bezier(0.1, 0., 0.2, 1.)));
        t.set_key(500, AnimValue::Vec2(Vec2::new(60., 20.)), Some(Ease::SpringBouncy));
        t.set_key(1100, AnimValue::Vec2(Vec2::new(10., 20.)), None);
        let t = m.ensure_track(AnimProperty::FillColor);
        t.set_key(0, AnimValue::Color(Color::rgb(255, 0, 0)), None);
        t.set_key(1000, AnimValue::Color(Color::rgb(0, 0, 255)), None);
        let s = css(&doc, id);
        assert!(s.contains("card-move 1s linear 0.1s 1 both"), "{s}");
        assert!(s.contains("0% { translate: 0px 0px; animation-timing-function: cubic-bezier(0.1, 0, 0.2, 1); }"), "{s}");
        assert!(s.contains("40% { translate: 50px 0px; animation-timing-function: linear(0 0%,"), "{s}");
        assert!(s.contains("#F00") && s.contains("#00F"), "{s}");
    }

    #[test]
    fn a_loop_and_a_mix_last_as_long_as_the_timeline() {
        let (mut doc, id) = layer();
        let page = doc.pages[0];
        doc.get_mut(id).unwrap().motion.clips = find_preset("Orbit").unwrap().instantiate(0, 0);
        let s = css(&doc, id);
        assert!(s.contains("card-move 2s linear 0s infinite both"), "{s}");
        assert!(s.matches("translate:").count() < 60, "{s}");
        doc.get_mut(id).unwrap().motion.clips = find_preset("Rise").unwrap().instantiate(200, 0);
        doc.timelines.insert(page, vds_doc::motion::TimelineSettings { looping: true, ..Default::default() });
        let s = css(&doc, id);
        assert!(s.contains("card-move 2s linear 0s infinite both") && s.contains("50% { translate: 0px 0px; }"), "{s}");
    }

    #[test]
    fn a_class_name_can_not_break_out() {
        let (mut doc, id) = layer();
        doc.get_mut(id).unwrap().motion.clips = find_preset("Rise").unwrap().instantiate(0, 0);
        assert!(motion_css(&doc, id, "1 {}</style>").unwrap().starts_with(".m-1-----style- {"));
    }
}
