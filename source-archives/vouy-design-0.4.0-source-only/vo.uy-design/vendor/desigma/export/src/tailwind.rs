//! Tailwind CSS output: markup with utility classes.

use crate::codegen::*;
use crate::css::css_for;
use crate::util::{attr as esc_attr, css_color, num, num2, plain_name};
use vds_doc::*;

/// HTML with Tailwind utility classes for `node` and its descendants. Values on the Tailwind
/// scale use tokens (`p-4`, `rounded-lg`), everything else exact arbitrary values (`w-[312px]`);
/// bound variables become CSS variable references (`bg-[var(--color-primary)]`). Instances
/// inside are written out, for a page has no tags of its own components.
pub fn tailwind_for(doc: &Document, node: NodeId) -> String {
    tailwind_with(doc, node, &Assets::of(doc, &[node]))
}

/// The same with picture names that several layers share.
pub fn tailwind_with(doc: &Document, node: NodeId, assets: &Assets) -> String {
    let mut o = Out::new("  ");
    markup(doc, node, Parent::root(), 0, assets, &mut o, false);
    o.finish()
}

/// Same markup for use inside JSX (`className`, escaped text).
pub(crate) fn jsx_markup(doc: &Document, node: NodeId, depth: usize, assets: &Assets, o: &mut Out) {
    markup(doc, node, Parent::root(), depth, assets, o, true);
}

const SPACING: [(f32, &str); 35] = [
    (0.0, "0"),
    (1.0, "px"),
    (2.0, "0.5"),
    (4.0, "1"),
    (6.0, "1.5"),
    (8.0, "2"),
    (10.0, "2.5"),
    (12.0, "3"),
    (14.0, "3.5"),
    (16.0, "4"),
    (20.0, "5"),
    (24.0, "6"),
    (28.0, "7"),
    (32.0, "8"),
    (36.0, "9"),
    (40.0, "10"),
    (44.0, "11"),
    (48.0, "12"),
    (52.0, "13"),
    (56.0, "14"),
    (60.0, "15"),
    (64.0, "16"),
    (72.0, "18"),
    (80.0, "20"),
    (96.0, "24"),
    (112.0, "28"),
    (128.0, "32"),
    (144.0, "36"),
    (160.0, "40"),
    (176.0, "44"),
    (192.0, "48"),
    (208.0, "52"),
    (224.0, "56"),
    (240.0, "60"),
    (256.0, "64"),
];

fn space_token(px: f32) -> Option<&'static str> {
    SPACING.iter().find(|(v, _)| (*v - px).abs() < 1e-3).map(|(_, t)| *t)
}

/// `prefix-token` or `prefix-[Npx]` / `prefix-[var(--x)]`.
fn spaced(prefix: &str, px: f32, var: Option<&Variable>) -> String {
    if let Some(v) = var {
        return format!("{prefix}-[{}]", css_var(v));
    }
    match space_token(px) {
        Some(t) => format!("{prefix}-{t}"),
        None => format!("{prefix}-[{}px]", num(px)),
    }
}

fn hex8(c: &Color, opacity: f32) -> String {
    let a = (c.a * opacity).clamp(0.0, 1.0);
    let base = format!("#{}", c.to_hex());
    if (a - 1.0).abs() < 0.002 {
        base
    } else {
        format!("{base}{:02X}", (a * 255.0).round() as u8)
    }
}

fn color_class(doc: &Document, n: &Node, key: &str, prefix: &str, c: &Color, opacity: f32, text: bool) -> String {
    match bound(doc, n, key) {
        Some(v) if text => format!("{prefix}-[color:{}]", css_var(v)),
        Some(v) => format!("{prefix}-[{}]", css_var(v)),
        None => format!("{prefix}-[{}]", hex8(c, opacity)),
    }
}

/// A CSS declaration as a class, for what has no class of its own.
fn arbitrary(property: &str, value: &str) -> String {
    let value = value.replace('\\', "\\\\").replace('_', "\\_").replace(", ", ",").replace(' ', "_");
    format!("[{property}:{value}]")
}

/// Declarations that no class above stands for.
const PLAIN: [&str; 13] = [
    "z-index",
    "isolation",
    "mix-blend-mode",
    "text-shadow",
    "-webkit-text-stroke-width",
    "-webkit-text-stroke-color",
    "font-feature-settings",
    "direction",
    "text-indent",
    "hanging-punctuation",
    "text-box",
    "white-space",
    "-webkit-text-fill-color",
];

fn radius_class(r: f32, size: Vec2) -> String {
    if r >= size.x.min(size.y) / 2.0 && r > 0.0 && size.x.min(size.y) > 0.0 && r >= 9999.0 {
        return "rounded-full".into();
    }
    match r as i32 {
        0 => "rounded-none".into(),
        4 => "rounded".into(),
        6 => "rounded-md".into(),
        8 => "rounded-lg".into(),
        12 => "rounded-xl".into(),
        16 => "rounded-2xl".into(),
        24 => "rounded-3xl".into(),
        _ => format!("rounded-[{}px]", num(r)),
    }
}

fn corner_classes(doc: &Document, n: &Node) -> Vec<String> {
    let keys = ["topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"];
    let r = n.corner_radii;
    let any_bound = keys.iter().any(|k| bound(doc, n, k).is_some());
    if !any_bound {
        if r.iter().all(|v| *v == 0.0) {
            return vec![];
        }
        if r.iter().all(|v| *v == r[0]) {
            return vec![radius_class(r[0], n.size)];
        }
    }
    if any_bound && keys.iter().all(|k| bound(doc, n, k).map(|v| v.id.as_str()) == bound(doc, n, keys[0]).map(|v| v.id.as_str())) {
        return vec![format!("rounded-[{}]", css_var(bound(doc, n, keys[0]).unwrap()))];
    }
    ["tl", "tr", "br", "bl"]
        .iter()
        .enumerate()
        .filter(|(i, _)| r[*i] > 0.0 || bound(doc, n, keys[*i]).is_some())
        .map(|(i, side)| match bound(doc, n, keys[i]) {
            Some(v) => format!("rounded-{side}-[{}]", css_var(v)),
            None => format!("rounded-{side}-[{}px]", num(r[i])),
        })
        .collect()
}

fn opacity_class(o: f32) -> Option<String> {
    if o >= 0.999 {
        return None;
    }
    let pct = (o * 100.0).round();
    if [0.0, 5.0, 10.0, 20.0, 25.0, 30.0, 40.0, 50.0, 60.0, 70.0, 75.0, 80.0, 90.0, 95.0].contains(&pct) && ((o * 100.0) - pct).abs() < 0.01 {
        Some(format!("opacity-{}", pct as i32))
    } else {
        Some(format!("opacity-[{}]", num2(o.max(0.0))))
    }
}

fn shadow_value(n: &Node) -> Option<String> {
    let mut parts = Vec::new();
    for e in &n.effects {
        match e {
            Effect::DropShadow { color, offset, radius, spread, visible: true, .. } => {
                parts.push(format!(
                    "{}px_{}px_{}px_{}px_{}",
                    num(offset.x),
                    num(offset.y),
                    num(*radius),
                    num(*spread),
                    css_color(color, 1.0).replace(", ", ",")
                ));
            }
            Effect::InnerShadow { color, offset, radius, spread, visible: true } => {
                parts.push(format!(
                    "inset_{}px_{}px_{}px_{}px_{}",
                    num(offset.x),
                    num(offset.y),
                    num(*radius),
                    num(*spread),
                    css_color(color, 1.0).replace(", ", ",")
                ));
            }
            Effect::Glass(g) if g.visible => {
                parts.extend(crate::css::glass_light(g).iter().map(|s| s.replace(", ", ",").replace(' ', "_")));
            }
            _ => {}
        }
    }
    (!parts.is_empty()).then(|| format!("shadow-[{}]", parts.join(",")))
}

fn size_class(prefix: &str, d: Dim, var: Option<&Variable>) -> Option<String> {
    match d {
        Dim::Fixed(px) => Some(spaced(prefix, px, var)),
        Dim::Hug | Dim::Fill => None,
    }
}

fn pad_classes(doc: &Document, n: &Node, al: &AutoLayout) -> Vec<String> {
    let keys = ["paddingTop", "paddingRight", "paddingBottom", "paddingLeft"];
    let var = |i: usize| bound(doc, n, keys[i]);
    let p = al.padding;
    if p.iter().all(|v| *v == 0.0) && keys.iter().all(|k| bound(doc, n, k).is_none()) {
        return vec![];
    }
    let same = |a: usize, b: usize| p[a] == p[b] && var(a).map(|v| &v.id) == var(b).map(|v| &v.id);
    if same(0, 1) && same(1, 2) && same(2, 3) {
        return vec![spaced("p", p[0], var(0))];
    }
    let mut out = Vec::new();
    if same(1, 3) {
        out.push(spaced("px", p[1], var(1)));
    } else {
        out.push(spaced("pr", p[1], var(1)));
        out.push(spaced("pl", p[3], var(3)));
    }
    if same(0, 2) {
        out.push(spaced("py", p[0], var(0)));
    } else {
        out.push(spaced("pt", p[0], var(0)));
        out.push(spaced("pb", p[2], var(2)));
    }
    // order: horizontal then vertical, zero sides dropped
    out.retain(|c| !c.ends_with("-0"));
    out
}

fn text_classes(doc: &Document, n: &Node, t: &TextProps, c: &mut Vec<String>) {
    let s = &t.style;
    c.push(format!("font-['{}']", plain_name(&s.font_family).replace('_', "\\_").replace(' ', "_")));
    let fs = match s.font_size as i32 {
        12 if s.font_size == 12.0 => Some("text-xs"),
        14 if s.font_size == 14.0 => Some("text-sm"),
        16 if s.font_size == 16.0 => Some("text-base"),
        18 if s.font_size == 18.0 => Some("text-lg"),
        20 if s.font_size == 20.0 => Some("text-xl"),
        24 if s.font_size == 24.0 => Some("text-2xl"),
        30 if s.font_size == 30.0 => Some("text-3xl"),
        36 if s.font_size == 36.0 => Some("text-4xl"),
        48 if s.font_size == 48.0 => Some("text-5xl"),
        60 if s.font_size == 60.0 => Some("text-6xl"),
        72 if s.font_size == 72.0 => Some("text-7xl"),
        _ => None,
    };
    match (bound(doc, n, "fontSize"), fs) {
        (Some(v), _) => c.push(format!("text-[length:{}]", css_var(v))),
        (None, Some(t)) => c.push(t.into()),
        (None, None) => c.push(format!("text-[{}px]", num(s.font_size))),
    }
    let w = match s.font_weight {
        100 => "font-thin",
        200 => "font-extralight",
        300 => "font-light",
        400 => "font-normal",
        500 => "font-medium",
        600 => "font-semibold",
        700 => "font-bold",
        800 => "font-extrabold",
        900 => "font-black",
        other => return c.push(format!("font-[{other}]")),
    };
    match bound(doc, n, "fontWeight") {
        Some(v) => c.push(format!("font-[{}]", css_var(v))),
        None => c.push(w.into()),
    }
    if s.italic {
        c.push("italic".into());
    }
    match (bound(doc, n, "lineHeight"), s.line_height) {
        (Some(v), _) => c.push(format!("leading-[{}]", css_var(v))),
        // The sizes of Tailwind bring a line height of their own.
        (None, LineHeight::Auto) => c.push("leading-[normal]".into()),
        (None, LineHeight::Pixels(p)) => c.push(spaced("leading", p, None)),
        (None, LineHeight::Percent(p)) => c.push(format!("leading-[{}]", num2(p / 100.0))),
    }
    match (bound(doc, n, "letterSpacing"), s.letter_spacing) {
        (Some(v), _) => c.push(format!("tracking-[{}]", css_var(v))),
        (None, l) if l != 0.0 => c.push(format!("tracking-[{}px]", num(l))),
        _ => {}
    }
    match s.align_h {
        TextAlignH::Left => {}
        TextAlignH::Center => c.push("text-center".into()),
        TextAlignH::Right => c.push("text-right".into()),
        TextAlignH::Justified => c.push("text-justify".into()),
    }
    match s.decoration {
        TextDecoration::None => {}
        TextDecoration::Underline => c.push("underline".into()),
        TextDecoration::Strikethrough => c.push("line-through".into()),
    }
    match s.case {
        TextCase::Original => {}
        TextCase::Upper => c.push("uppercase".into()),
        TextCase::Lower => c.push("lowercase".into()),
        TextCase::Title => c.push("capitalize".into()),
        TextCase::SmallCaps => c.push("[font-variant:small-caps]".into()),
    }
    if let [Paint { kind: PaintKind::Solid(color), opacity, .. }] = shown(&s.fills)[..] {
        c.push(color_class(doc, n, "fills/0", "text", color, *opacity, true));
    }
}

pub(crate) fn classes(doc: &Document, n: &Node, parent: Parent) -> Vec<String> {
    let mut c: Vec<String> = Vec::new();
    let sz = sizes(n, parent);
    let own_al = n.kind.frame_props().and_then(|f| f.auto_layout);
    let has_children = !visible_children(doc, n).is_empty();
    let abs_children = visible_children(doc, n).iter().any(|k| own_al.is_none() || k.layout_child.absolute);

    if let Some((x, y)) = offset(n, parent, &sz) {
        c.push("absolute".into());
        c.push(format!("left-[{}px]", num(x)));
        c.push(format!("top-[{}px]", num(y)));
    } else if has_children && abs_children && n.kind.is_container() {
        c.push("relative".into());
    }
    if matches!(n.kind, NodeKind::Line) && n.stroke.weight > 0.0 && !shown(&n.stroke.paints).is_empty() {
        c.push(format!("-my-[{}px]", num(n.stroke.weight / 2.0)));
    }
    if let Some(turn) = turn_css(n) {
        c.push(match turn.strip_prefix("rotate(").and_then(|t| t.strip_suffix(')')) {
            Some(deg) => format!("rotate-[{deg}]"),
            None => arbitrary("transform", &turn),
        });
    }
    if let Some(al) = own_al {
        c.push("flex".into());
        if al.direction == LayoutDirection::Vertical {
            c.push("flex-col".into());
        }
        if al.wrap {
            c.extend(["flex-wrap".into(), "content-start".into()]);
        }
        match al.primary_align {
            LayoutAlign::Center => c.push("justify-center".into()),
            LayoutAlign::End => c.push("justify-end".into()),
            LayoutAlign::SpaceBetween => c.push("justify-between".into()),
            _ => {}
        }
        match al.counter_align {
            LayoutAlign::Center => c.push("items-center".into()),
            LayoutAlign::End => c.push("items-end".into()),
            LayoutAlign::Baseline => c.push("items-baseline".into()),
            _ => c.push("items-start".into()),
        }
        let along = if al.primary_align == LayoutAlign::SpaceBetween { 0.0 } else { al.item_spacing };
        if al.wrap && (al.counter_spacing - along).abs() > 1e-4 {
            let (main, cross) = if al.direction == LayoutDirection::Horizontal { ("gap-x", "gap-y") } else { ("gap-y", "gap-x") };
            c.extend((along > 0.0).then(|| spaced(main, along, bound(doc, n, "itemSpacing"))));
            c.extend((al.counter_spacing > 0.0).then(|| spaced(cross, al.counter_spacing, None)));
        } else if along > 0.0 {
            c.push(spaced("gap", along, bound(doc, n, "itemSpacing")));
        }
        c.extend(pad_classes(doc, n, &al));
    }
    // size
    let main_fill = |is_w: bool| sz.in_flow && (is_w == sz.row_parent);
    for (is_w, d) in [(true, sz.w), (false, sz.h)] {
        match d {
            Dim::Fill if main_fill(is_w) => {
                if !c.contains(&"flex-1".to_string()) {
                    c.push("flex-1".into());
                }
            }
            Dim::Fill => c.push("self-stretch".into()),
            _ => {}
        }
    }
    if let Some(w) = size_class("w", sz.w, bound(doc, n, "width")) {
        c.push(w);
    }
    if let Some(h) = size_class("h", sz.h, bound(doc, n, "height")) {
        c.push(h);
    }
    if sz.in_flow && !c.contains(&"flex-1".to_string()) && (matches!(sz.w, Dim::Fixed(_)) || matches!(sz.h, Dim::Fixed(_))) {
        c.push("shrink-0".into());
    }
    let css = css_for(doc, n.id);
    let css: Vec<(&str, &str)> = css.lines().filter_map(|l| l.trim_end_matches(';').split_once(": ")).collect();
    let copy = |c: &mut Vec<String>, wanted: &dyn Fn(&str) -> bool| c.extend(css.iter().filter(|(p, _)| wanted(p)).map(|(p, v)| arbitrary(p, v)));
    // fills
    if let Some(t) = text_of(n) {
        text_classes(doc, n, t, &mut c);
        copy(&mut c, &|p| p == "background");
        // Tailwind may put the background after this, which would undo it.
        let clips = css.iter().filter(|(p, _)| p.ends_with("background-clip"));
        c.extend(clips.map(|(p, v)| format!("!{}", arbitrary(p, v))));
    } else if !matches!(n.kind, NodeKind::Line) {
        match shown(&n.fills)[..] {
            [] => {}
            [Paint { kind: PaintKind::Solid(color), opacity, .. }] => {
                let at = n.fills.iter().position(|p| p.visible && p.opacity > 0.0).unwrap_or(0);
                c.push(color_class(doc, n, &format!("fills/{at}"), "bg", color, *opacity, false));
            }
            _ => copy(&mut c, &|p| p == "background"),
        }
    }
    // stroke
    let line = matches!(n.kind, NodeKind::Line);
    let simple = line || (n.stroke.align == StrokeAlign::Inside && n.stroke.side_weights.is_none());
    match shown(&n.stroke.paints).first() {
        Some(Paint { kind: PaintKind::Solid(color), opacity, .. }) if simple && n.stroke.weight > 0.0 && text_of(n).is_none() => {
            let w = n.stroke.weight;
            let side = if line { "border-t" } else { "border" };
            c.push(match w as i32 {
                1 if w == 1.0 => side.to_string(),
                2 | 4 | 8 if w.fract() == 0.0 => format!("{side}-{}", w as i32),
                _ => format!("{side}-[{}px]", num(w)),
            });
            if n.stroke.dashes.iter().any(|d| *d > 0.0) {
                c.push("border-dashed".into());
            }
            c.push(color_class(doc, n, "strokes/0", "border", color, *opacity, false));
        }
        _ => copy(&mut c, &|p| p != "border-radius" && (p.starts_with("border") || p.starts_with("outline"))),
    }
    // shape
    match &n.kind {
        NodeKind::Ellipse(_) if (n.size.x - n.size.y).abs() < 1e-3 => c.push("rounded-full".into()),
        NodeKind::Ellipse(_) => c.push("rounded-[50%]".into()),
        NodeKind::Rectangle | NodeKind::Frame(_) | NodeKind::Component(_) | NodeKind::ComponentSet(_) | NodeKind::Instance { .. } => {
            c.extend(corner_classes(doc, n))
        }
        _ => {}
    }
    if n.kind.frame_props().map(|f| f.clips_content).unwrap_or(false) && has_children {
        c.push("overflow-hidden".into());
    }
    // effects
    if text_of(n).is_none() {
        c.extend(shadow_value(n));
    }
    for e in n.effects.iter().filter(|e| matches!(e, Effect::LayerBlur { .. }) && e.blur_radius() > 0.0) {
        c.push(format!("blur-[{}px]", num(e.blur_radius() / 2.0)));
    }
    if let Some(blur) = crate::css::backdrop_blur(n) {
        c.push(format!("backdrop-blur-[{}px]", num(blur)));
    }
    match bound(doc, n, "opacity") {
        Some(v) => c.push(format!("opacity-[calc({}/100)]", css_var(v))),
        None => c.extend(opacity_class(n.opacity)),
    }
    copy(&mut c, &|p| PLAIN.contains(&p));
    c
}

fn shown(paints: &[Paint]) -> Vec<&Paint> {
    paints.iter().filter(|p| p.visible && p.opacity > 0.0).collect()
}

/// ` name="value"` attributes of an instance's component properties.
pub(crate) fn instance_attrs(doc: &Document, n: &Node) -> String {
    let mut o = String::new();
    for (name, lit) in instance_args(doc, n) {
        match lit {
            PropLit::Bool(true) => o.push_str(&format!(" {name}")),
            PropLit::Bool(false) => o.push_str(&format!(" {name}={{false}}")),
            PropLit::Text(t) => o.push_str(&format!(" {name}=\"{}\"", esc_attr(&t))),
            PropLit::Instance(v) => o.push_str(&format!(" {name}={{<{v} />}}")),
        }
    }
    o
}

fn markup(doc: &Document, id: NodeId, parent: Parent, depth: usize, assets: &Assets, o: &mut Out, jsx: bool) {
    let Some(n) = doc.get(id) else { return };
    if !n.visible && !parent.root {
        return;
    }
    let attr = if jsx { "className" } else { "class" };
    let cls = classes(doc, n, parent).join(" ");
    let class_attr = if cls.is_empty() { String::new() } else { format!(" {attr}=\"{}\"", esc_attr(&cls)) };

    if jsx && matches!(n.kind, NodeKind::Instance { .. }) && !parent.root {
        o.line(depth, format!("<{}{}{class_attr} />", view_name(doc, n), instance_attrs(doc, n)));
        return;
    }
    if is_vector_asset(doc, id) {
        let src = format!("/assets/{}.svg", assets.name(n));
        let (w, h, placing) = picture_box(doc, n);
        let size = if jsx {
            format!(" width={{{}}} height={{{}}}", num(w), num(h))
        } else {
            format!(" width=\"{}\" height=\"{}\"", num(w), num(h))
        };
        // The look is in the file already.
        let places = ["absolute", "left-", "top-", "rotate-", "flex-1", "self-", "shrink-", "[z-index:", "[transform:", "[mix-blend-mode:"];
        let placing = placing.iter().map(|(p, v)| arbitrary(p, v));
        // Tailwind lets pictures shrink with their box.
        let kept = cls.split(' ').filter(|c| places.iter().any(|p| c.starts_with(p))).map(String::from).chain(placing).chain(["max-w-none".into()]);
        let kept = kept.collect::<Vec<_>>().join(" ");
        let class_attr = format!(" {attr}=\"{}\"", esc_attr(&kept));
        o.line(depth, format!("<img src=\"{src}\" alt=\"{}\"{size}{class_attr} />", esc_attr(&n.name)));
        return;
    }
    if let Some(t) = text_of(n) {
        let words = if jsx {
            paragraphs(t, "<br />", crate::react::jsx_text, |g| format!("<span className=\"block h-[{}px]\" />", num(g)))
        } else {
            paragraphs(t, "<br>", |s| crate::html::escape(s, false), |g| format!("<span class=\"block h-[{}px]\"></span>", num(g)))
        };
        o.line(depth, format!("<p{class_attr}>{words}</p>"));
        return;
    }
    let tag = if matches!(n.kind, NodeKind::Section) { "section" } else { "div" };
    let kids = visible_children(doc, n);
    if kids.is_empty() {
        if jsx {
            o.line(depth, format!("<{tag}{class_attr} />"));
        } else {
            o.line(depth, format!("<{tag}{class_attr}></{tag}>"));
        }
        return;
    }
    o.line(depth, format!("<{tag}{class_attr}>"));
    let me = Parent::of(n);
    for k in kids {
        markup(doc, k.id, me, depth + 1, assets, o, jsx);
    }
    o.line(depth, format!("</{tag}>"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::fixture;

    #[test]
    fn golden_card() {
        let (d, id) = fixture::card();
        let expected = r####"<div class="flex flex-col items-start gap-2 p-4 w-[312px] h-[200px] bg-[#FFFFFF] border border-[#E5E5E5] rounded-lg overflow-hidden shadow-[0px_4px_8px_0px_rgba(0,0,0,0.25)]">
  <p class="font-['Inter'] text-xl font-semibold leading-[normal] text-[#111111]">Hello world</p>
  <p class="self-stretch font-['Inter'] text-sm font-normal leading-5 text-center text-[color:var(--color-text-muted)]">Body copy</p>
  <div class="flex justify-center items-center gap-[var(--spacing-md)] px-3 py-2 self-stretch bg-[var(--color-primary)] rounded">
    <div class="w-20 h-8 shrink-0"></div>
    <div class="w-6 h-6 shrink-0 bg-[#FF0000] rounded-full"></div>
  </div>
</div>"####;
        assert_eq!(tailwind_for(&d, id), expected);
    }

    #[test]
    fn exact_values_when_off_scale() {
        let (mut d, id) = fixture::card();
        d.get_mut(id).unwrap().size = Vec2::new(313.0, 200.0);
        d.get_mut(id).unwrap().corner_radii = [10.0, 10.0, 0.0, 0.0];
        d.get_mut(id).unwrap().opacity = 0.37;
        let out = tailwind_for(&d, id);
        assert!(out.contains("w-[313px]"), "{out}");
        assert!(out.contains("rounded-tl-[10px] rounded-tr-[10px]"), "{out}");
        assert!(out.contains("opacity-[0.37]"), "{out}");
    }

    #[test]
    fn names_of_fonts_and_pictures_cannot_break_out() {
        let evil = "x\"><script>alert(1)</script>'`${alert(2)}{alert(3)}]\n\u{2028};alert(5);//";
        let (mut d, id) = fixture::card();
        d.get_mut(id).unwrap().fills = vec![Paint {
            kind: PaintKind::Image { image_ref: evil.into(), scale_mode: ImageScaleMode::Fill, props: Default::default() },
            ..Paint::solid(Color::WHITE)
        }];
        let text = d.get(id).unwrap().children[0];
        if let NodeKind::Text(t) = &mut d.get_mut(text).unwrap().kind {
            t.style.font_family = evil.into();
        }
        let plain = crate::react::ReactOptions::default();
        for code in [tailwind_for(&d, id), crate::react_with(&d, id, &crate::react::ReactOptions { tailwind: true }), crate::react_with(&d, id, &plain), crate::html_for(&d, id)] {
            assert!(!code.contains("<script") && !code.contains("x\">") && !code.contains("{alert") && !code.contains("\n;alert"), "{code}");
        }
        let class = tailwind_for(&d, id).lines().next().unwrap().to_string();
        assert_eq!(class.matches('"').count(), 2, "{class}");
    }
}
