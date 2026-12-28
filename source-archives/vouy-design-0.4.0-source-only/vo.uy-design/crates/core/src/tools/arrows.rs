//! `design_arrows`: arrows that join layers and follow them.

use serde_json::{Value, json};
use vds_doc::ConnectorEnd;

use super::extra::{Extra, page_schema, shown_page, text};
use super::operation::{Applied, Finder, ids_schema};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::arrows::{ArrowEnd, ArrowLine, ArrowLook};

const LOOK: &[&str] = &["line", "start", "end", "label"];
const LINES: [(&str, ArrowLine); 3] = [("elbow", ArrowLine::Elbowed), ("straight", ArrowLine::Straight), ("curved", ArrowLine::Curved)];
const ENDS: [(&str, ArrowEnd); 5] =
    [("none", ArrowEnd::None), ("arrow", ArrowEnd::Arrow), ("triangle", ArrowEnd::Triangle), ("circle", ArrowEnd::Circle), ("diamond", ArrowEnd::Diamond)];

pub const ARROWS: Extra = Extra {
    op: "arrows",
    actions: &[("join", &["ids"], LOOK), ("set", &["ids"], LOOK), ("turn", &["ids"], &[])],
    reads: &[("list", &[], &["page"])],
    fields,
    apply,
    look,
};

fn fields() -> Value {
    let end = |what: &str| json!({"type": "string", "enum": ENDS.map(|e| e.0), "description": what});
    json!({
        "action": "join draws an arrow from each layer to the next one in ids. The arrows stay attached when the layers move. set changes arrows, turn makes them point the other way, list shows the arrows of a page",
        "ids": ids_schema(),
        "line": {"type": "string", "enum": LINES.map(|l| l.0), "description": "elbow if left out"},
        "start": end("Mark at the start, none if left out"),
        "end": end("Mark at the end, arrow if left out"),
        "label": {"type": "string", "maxLength": 200, "description": "Words in the middle of the arrow. Empty removes them"},
        "page": page_schema()
    })
}

fn named<T: Copy>(list: &[(&str, T)], args: &Value, key: &str) -> Option<T> {
    list.iter().find(|(name, _)| *name == text(args, key)).map(|(_, v)| *v)
}

fn name_of<T: PartialEq>(list: &[(&'static str, T)], v: T) -> &'static str {
    list.iter().find(|(_, have)| *have == v).map_or("", |(name, _)| name)
}

fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let ids = find.layers(e, args)?;
    let look = ArrowLook {
        line: named(&LINES, args, "line"),
        start: named(&ENDS, args, "start"),
        end: named(&ENDS, args, "end"),
        label: args["label"].as_str().map(str::to_string),
    };
    match text(args, "action") {
        "join" => {
            if ids.len() < 2 {
                return Err(EditError::invalid("Name at least two layers."));
            }
            return Ok(Applied::of(e.join_layers(&ids, &look)?));
        }
        "set" => e.restyle_arrows(&ids, &look)?,
        _ => e.turn_arrows(&ids)?,
    }
    Ok(Applied::of(ids))
}

fn look(e: &Editor, args: &Value) -> EditResult<Value> {
    let page = shown_page(e, args)?;
    let mut list = Vec::new();
    let to = |end: &ConnectorEnd| end.node.filter(|id| e.doc.get(*id).is_some()).map(|id| id.0);
    e.doc.walk(page, |n, _| {
        if let Some(c) = e.arrow_of(n.id) {
            list.push(json!({"id": n.id.0, "from": to(&c.start), "to": to(&c.end), "line": name_of(&LINES, c.line), "start": name_of(&ENDS, c.start_cap),
                "end": name_of(&ENDS, c.end_cap), "label": c.label.as_ref().map(|l| &l.content)}));
        }
    });
    Ok(json!({"arrows": list}))
}
