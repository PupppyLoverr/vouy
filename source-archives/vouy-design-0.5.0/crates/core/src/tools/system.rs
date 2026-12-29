//! `design_system`: one design system from several screens, applying it, and variations of a frame.

use serde_json::{Value, json};
use vds_doc::NodeId;

use super::{Reply, Tool, ToolError, Tools, ids, page_field, revision, with_revision};
use crate::editor::Editor;
use crate::ops::{SystemReport, Variation};

pub fn tool() -> Tool {
    let id = json!({"type": "integer", "minimum": 1});
    Tool {
        name: "design_system",
        description: "Works on the look of whole screens. extract makes color variables, text styles and corner variables from what the layers in ids use \
             (for several screenshots: draft each, then extract from all of them). apply links the layers in ids to the variables and styles of the file \
             that are nearest, for \"apply my design system\". variations makes copies of the frame ids[0] beside it, for \"make 3 variants\": \
             dark, new accent and soft, or those named in kinds. Change them further with the other tools.",
        schema: with_revision(
            json!({
                "action": {"type": "string", "enum": ["extract", "apply", "variations"]},
                "ids": {"type": "array", "minItems": 1, "maxItems": 100, "items": id, "description": "Frames or layers. For variations exactly one frame"},
                "kinds": {"type": "array", "minItems": 1, "maxItems": 3, "items": {"type": "string", "enum": ["dark", "accent", "soft"]}},
                "page": page_field()
            }),
            &["action", "ids"],
        ),
        read_only: false,
    }
}

pub fn run(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    let layers: Vec<NodeId> = ids(args);
    let open = t.open(args)?;
    let mut e = Editor::open(open.doc.clone());
    let counts = |r: SystemReport| json!({"colors": r.colors, "text_styles": r.text_styles, "corner_variables": r.radii, "linked": r.linked});
    let mut out = match args["action"].as_str().unwrap_or_default() {
        "extract" => counts(e.extract_design_system(&layers)?),
        "apply" => counts(e.apply_design_system(&layers)?),
        _ => {
            let [one] = layers[..] else { return Err(ToolError("variations takes exactly one frame in ids.".into())) };
            let kinds: Vec<Variation> = match args["kinds"].as_array() {
                Some(list) => list
                    .iter()
                    .filter_map(|k| match k.as_str()? {
                        "dark" => Some(Variation::Dark),
                        "accent" => Some(Variation::Accent),
                        "soft" => Some(Variation::Soft),
                        _ => None,
                    })
                    .collect(),
                None => Variation::ALL.to_vec(),
            };
            let made = e.make_variations(one, &kinds)?;
            json!({"ids": made.iter().map(|i| i.0).collect::<Vec<_>>()})
        }
    };
    let (stamp, undo) = t.save(&open, &e.doc)?;
    out["revision"] = json!(revision(&stamp));
    if !undo {
        out["undo"] = json!(false);
    }
    Ok(out.into())
}
