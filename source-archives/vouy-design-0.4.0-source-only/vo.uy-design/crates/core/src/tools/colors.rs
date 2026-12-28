//! `design_colors`: tints and shades, contrast, and the colours of a picture.

use serde_json::{Value, json};
use vds_doc::{NodeKind, PaintKind};

use super::extra::{Extra, color, float, name_schema, page_schema, shown_page, text};
use super::look::{self, number};
use super::operation::{Applied, Finder, ids_schema, range};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::colors::{over, palette, readable, scale};

/// Texts that a check lists.
const MAX_TEXTS: usize = 500;
const MAX_COLORS: usize = 100;

pub const COLORS: Extra = Extra {
    op: "colors",
    actions: &[("add_scale", &["name", "color"], &[]), ("add", &["colors"], &[]), ("fix_contrast", &["ids"], &["least"])],
    reads: &[("scale", &["color"], &[]), ("contrast", &[], &["page", "least"]), ("palette", &["ids"], &[])],
    fields,
    apply,
    look,
};

fn fields() -> Value {
    json!({
        "action": "add_scale adds eleven tints and shades of a color as variables, like \"Brand/50\" to \"Brand/950\". add adds the colors given. \
                   fix_contrast makes the fill of texts darker or lighter until they can be read. contrast lists the texts of a page that are too faint",
        "name": name_schema("Name of the scale"),
        "color": look::color_schema(),
        "colors": {"type": "object", "additionalProperties": look::color_schema(), "description": "Names and colors"},
        "ids": ids_schema(),
        "least": range(1., 21., "Contrast to reach. If left out 4.5, and 3 for large text, which is AA of WCAG"),
        "page": page_schema()
    })
}

fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    match text(args, "action") {
        "add_scale" => {
            let made = e.add_color_scale(color(args, "color")?, text(args, "name"))?;
            Ok(Applied { count: Some(("added", made.len())), ..Default::default() })
        }
        "add" => {
            let list = args["colors"].as_object().into_iter().flatten();
            let one =
                |(name, c): (&String, &Value)| Ok((name.clone(), look::color(c.as_str().unwrap_or_default(), name).map_err(|e| EditError::invalid(e.0))?));
            let colors = list.map(one).collect::<EditResult<Vec<_>>>()?;
            if colors.len() > MAX_COLORS {
                return Err(EditError::invalid(format!("Add at most {MAX_COLORS} colors at once.")));
            }
            let made = e.add_colors(&colors)?;
            Ok(Applied { count: Some(("added", made.len())), ..Default::default() })
        }
        _ => {
            let ids = find.layers(e, args)?;
            let changed = e.make_legible(&ids, float(args, "least"))?;
            Ok(Applied { count: Some(("fixed", changed.len())), ..Applied::of(changed) })
        }
    }
}

fn look(e: &Editor, args: &Value) -> EditResult<Value> {
    match text(args, "action") {
        "scale" => {
            let steps = scale(color(args, "color")?);
            Ok(json!({"scale": steps.iter().map(|(step, c)| json!({"step": step, "color": format!("#{}", c.to_hex())})).collect::<Vec<_>>()}))
        }
        "palette" => {
            let ids = Finder(&Default::default()).layers(e, args)?;
            let hash = ids.iter().filter_map(|id| e.doc.get(*id)).flat_map(|n| &n.fills).find_map(|p| match &p.kind {
                PaintKind::Image { image_ref, .. } => Some(image_ref),
                _ => None,
            });
            let bytes = hash.and_then(|h| e.doc.images.get(h)).ok_or_else(|| EditError::invalid("None of these layers has a picture."))?;
            let colors = palette(bytes, 6)?;
            Ok(json!({"colors": colors.iter().map(|c| format!("#{}", c.to_hex())).collect::<Vec<_>>()}))
        }
        _ => {
            let page = shown_page(e, args)?;
            let (mut faint, mut checked, mut unknown) = (Vec::new(), 0, 0);
            e.doc.walk(page, |n, _| {
                if !matches!(n.kind, NodeKind::Text(_)) || !n.visible {
                    return;
                }
                let Some(now) = e.legible(n.id) else {
                    unknown += 1;
                    return;
                };
                checked += 1;
                let (front, back, least) = (now.front, now.back, float(args, "least").unwrap_or(now.needs()));
                if now.ratio < least && faint.len() < MAX_TEXTS {
                    let better = readable(over(front, back), back, least).map(|c| format!("#{}", c.to_hex()));
                    faint.push(json!({"id": n.id.0, "name": n.name, "contrast": number((now.ratio * 100.).floor() / 100.), "needs": number(least),
                        "color": format!("#{}", front.to_hex()), "behind": format!("#{}", back.to_hex()), "better": better}));
                }
            });
            Ok(json!({"checked": checked, "over_pictures": unknown, "too_faint": faint}))
        }
    }
}
