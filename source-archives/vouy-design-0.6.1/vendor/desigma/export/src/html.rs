//! Plain HTML output with inline styles.

use crate::codegen::*;
use crate::css::css_for;
use crate::util::num;
use vds_doc::*;

/// HTML with `style` attributes for `node` and its descendants. Bound variables stay `var(--token)`
/// references. HTML has no components, so instances are written out with their layers.
pub fn html_for(doc: &Document, node: NodeId) -> String {
    html_with(doc, node, &Assets::of(doc, &[node]))
}

/// The same with picture names that several layers share.
pub fn html_with(doc: &Document, node: NodeId, assets: &Assets) -> String {
    let mut o = Out::new("  ");
    element(doc, node, true, 0, assets, &mut o);
    o.finish()
}

pub(crate) fn escape(s: &str, attribute: bool) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' if attribute => o.push_str("&quot;"),
            '\n' if !attribute => o.push_str("<br>"),
            c => o.push(c),
        }
    }
    o
}

/// All an element needs to look like its layer on a page without other styles.
pub(crate) fn declarations(doc: &Document, n: &Node, root: bool) -> Vec<(String, String)> {
    let asset = is_vector_asset(doc, n.id);
    let css = css_for(doc, n.id);
    let split = |l: &str| l.trim_end_matches(';').split_once(": ").map(|(p, v)| (p.to_string(), v.to_string()));
    // The root is placed by the page it is put on.
    let skip = |p: &str| (root && matches!(p, "position" | "left" | "top")) || (asset && !places(p));
    let mut out: Vec<(String, String)> = css.lines().filter_map(split).filter(|(p, _)| !skip(p)).collect();
    let has = |out: &[(String, String)], name: &str| out.iter().any(|(p, _)| p == name);
    if asset {
        out.extend(picture_box(doc, n).2.into_iter().map(|(p, v)| (p.to_string(), v)));
    } else if holds_placed(doc, n) && !has(&out, "position") {
        out.insert(0, ("position".into(), "relative".into()));
    }
    // Sizes of a layer include its padding and its stroke.
    if ["padding", "border", "border-width"].iter().any(|p| has(&out, p)) {
        out.push(("box-sizing".into(), "border-box".into()));
    }
    if text_of(n).is_some() {
        out.push(("margin".into(), "0".into()));
    }
    out
}

fn style(doc: &Document, n: &Node, root: bool) -> String {
    let out: Vec<String> = declarations(doc, n, root).iter().map(|(p, v)| format!("{p}: {v};")).collect();
    if out.is_empty() {
        return String::new();
    }
    let joined = out.join(" ");
    // Quotes of font names read better when they are not the quotes of the attribute.
    let joined = if joined.contains('\'') { joined } else { joined.replace('"', "'") };
    format!(" style=\"{}\"", escape(&joined, true))
}

fn element(doc: &Document, id: NodeId, root: bool, depth: usize, assets: &Assets, o: &mut Out) {
    let Some(n) = doc.get(id).filter(|n| n.visible || root) else { return };
    let style = style(doc, n, root);
    if is_vector_asset(doc, id) {
        let (src, alt) = (assets.name(n), escape(&n.name, true));
        let (w, h, _) = picture_box(doc, n);
        return o.line(depth, format!("<img src=\"/assets/{src}.svg\" alt=\"{alt}\" width=\"{}\" height=\"{}\"{style}>", num(w), num(h)));
    }
    if let Some(t) = text_of(n) {
        return o.line(depth, format!("<p{style}>{}</p>", paragraphs(t, "<br>", |s| escape(s, false), |g| format!("<span style=\"display: block; height: {}px;\"></span>", num(g)))));
    }
    let tag = if matches!(n.kind, NodeKind::Section) { "section" } else { "div" };
    let kids = visible_children(doc, n);
    if kids.is_empty() {
        return o.line(depth, format!("<{tag}{style}></{tag}>"));
    }
    o.line(depth, format!("<{tag}{style}>"));
    for k in kids {
        element(doc, k.id, false, depth + 1, assets, o);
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
        let html = html_for(&d, id);
        let lines: Vec<&str> = html.lines().collect();
        assert_eq!(
            lines[0],
            "<div style=\"display: flex; width: 312px; height: 200px; padding: 16px; flex-direction: column; align-items: flex-start; gap: 8px; \
             background: #FFF; border: 1px solid #E5E5E5; border-radius: 8px; overflow: hidden; box-shadow: 0px 4px 8px 0px rgba(0, 0, 0, 0.25); \
             box-sizing: border-box;\">"
        );
        assert!(lines[1].starts_with("  <p style=\"") && lines[1].ends_with("margin: 0;\">Hello world</p>"), "{html}");
        assert!(html.contains("var(--color-primary)") && !html.contains("<Button"), "{html}");
        assert_eq!(lines.last(), Some(&"</div>"));
    }

    #[test]
    fn names_and_texts_cannot_break_out() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let id = d.alloc_id();
        let mut frame = Node::frame(id, Rect::new(5.0, 6.0, 90.0, 90.0));
        frame.visible = false;
        let id = d.insert(page, frame).unwrap();
        let star = d.alloc_id();
        let mut star = Node::new(star, NodeKind::Star { count: 5, inner_ratio: 0.5 });
        star.name = "a\"><script>".into();
        d.insert(id, star).unwrap();
        let text = d.alloc_id();
        let mut text = Node::new(text, NodeKind::Text(TextProps { content: "<b>&\n\"x\"".into(), ..Default::default() }));
        if let NodeKind::Text(t) = &mut text.kind {
            t.style.font_family = "Odd\" onclick=\"x".into();
        }
        d.insert(id, text).unwrap();
        let html = html_for(&d, id);
        assert!(html.starts_with("<div style=\"position: relative;"), "a hidden layer that was asked for shows, and holds what is placed in it: {html}");
        assert!(html.contains("&lt;b&gt;&amp;<br>\"x\"</p>") && !html.contains("<script") && !html.contains("onclick=\""), "{html}");
        assert!(html_for(&d, NodeId(999)).is_empty());
    }
}
