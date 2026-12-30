//! Offset paths, live corners, width profiles, image trace and text along a path.

use serde_json::{Value, json};

use super::extra::{Extra, float, text};
use super::operation::{Actions, Applied, BIG, Finder, ids_schema, one_of, range, target_schema};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::WidthProfile;

pub const SHAPES: Extra = Extra { op: "shapes", actions: ACTIONS, reads: &[], fields, apply, look: |_, _| Ok(Value::Null) };

const ACTIONS: &Actions = &[
    ("offset", &["ids", "distance"], &[]),
    ("corners", &["ids", "radius"], &["points"]),
    ("width_profile", &["ids", "profile"], &[]),
    ("trace_image", &["ids"], &["level"]),
    ("text_on_path", &["ids", "path"], &["start"]),
];

fn fields() -> Value {
    json!({
        "action": "offset grows or shrinks shapes. corners rounds points and keeps the radius editable. width_profile turns a stroke into a shape of changing width. \
            trace_image draws a vector shape around the dark parts of a picture. text_on_path bends a text along another layer",
        "ids": ids_schema(),
        "distance": range(-1000., 1000., "Pixels, negative to shrink"),
        "radius": range(0., 10_000., "Corner radius"),
        "points": {"type": "array", "maxItems": 10_000, "items": {"type": "integer", "minimum": 0, "maximum": 100_000}, "description": "Numbers of the points, all if left out"},
        "profile": one_of(&WidthProfile::ALL.map(|p| p.1), "How the width changes"),
        "level": range(0., 1., "Where dark ends, 0.5 if left out"),
        "path": target_schema("The layer whose line the text follows"),
        "start": range(-BIG, BIG, "Pixels along the line where the text begins")
    })
}

fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let ids = find.layers(e, args)?;
    let points: Vec<usize> = args["points"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|i| i as usize).collect();
    let mut made = Vec::new();
    for id in ids {
        made.push(match text(args, "action") {
            "offset" => e.offset_path(id, float(args, "distance").unwrap_or_default())?,
            "corners" => {
                e.set_point_corners(id, &points, float(args, "radius").unwrap_or_default())?;
                id
            }
            "width_profile" => {
                let profile = WidthProfile::ALL.iter().find(|p| p.1 == text(args, "profile"));
                e.width_profile(id, profile.ok_or_else(|| EditError::invalid("There is no such profile."))?.0)?
            }
            "trace_image" => e.trace_image(id, float(args, "level").unwrap_or(0.5))?,
            _ => {
                let path = find.node_in(e, args, "path")?;
                e.text_on_path(id, path, float(args, "start").unwrap_or_default())?
            }
        });
    }
    Ok(Applied::of(made))
}
