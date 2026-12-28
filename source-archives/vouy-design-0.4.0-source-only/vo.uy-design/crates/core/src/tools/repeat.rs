//! `design_repeat`: grids of copies, and rows of data that fill them.

use serde_json::{Value, json};
use vds_doc::Vec2;

use super::extra::{Extra, float, index, text};
use super::operation::{Applied, Finder, ids_schema, range};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::{MAX_COPIES, Sample, Slot, Source, Table};

pub const REPEAT: Extra = Extra {
    op: "repeat",
    actions: &[
        ("make", &["ids"], &["across", "down", "gap", "row_gap"]),
        ("set", &["ids", "count"], &["across"]),
        ("fill", &["ids"], &["rows", "columns", "samples", "one_each"]),
    ],
    reads: &[("fields", &["ids"], &[])],
    fields,
    apply,
    look,
};

fn fields() -> Value {
    let count = |what: &str| json!({"type": "integer", "minimum": 1, "maximum": MAX_COPIES, "description": what});
    let names = |what: &str| json!({"type": "object", "additionalProperties": {"type": "string", "maxLength": 200}, "description": what});
    let cell = json!({"anyOf": [{"type": "string", "maxLength": 100_000}, {"type": "number"}, {"type": "boolean"}]});
    let row =
        json!({"anyOf": [{"type": "object"}, {"type": "array", "maxItems": 100, "items": cell}, {"type": "string", "maxLength": 100_000}, {"type": "number"}]});
    json!({
        "action": "make puts the layers into a grid of copies. set changes how many copies a grid has. fill puts row 1 into the first copy, row 2 into the second and so on, and starts again after the last row",
        "ids": ids_schema(),
        "across": count("Copies in a line, 2 if left out"),
        "down": count("Lines, 2 if left out"),
        "count": count("All copies of the grid"),
        "gap": range(0., 10_000., "Space between copies in a line, 16 if left out"),
        "row_gap": range(0., 10_000., "Space between the lines, the same as gap if left out"),
        "rows": {"type": "array", "minItems": 1, "maxItems": crate::ops::MAX_ROWS, "items": row, "description": "Objects whose keys are the names of the text layers, lists of words, or plain words"},
        "columns": names("Which key of the rows goes into which layer: {\"name of the layer\": \"key\"}. Needed only when the names differ"),
        "samples": names("Sample words for layers without data: {\"name of the layer\": \"names\"}. One of names, emails, companies, cities, dates, prices, numbers, sentences"),
        "one_each": {"type": "boolean", "description": "Make as many copies as there are rows. A single layer becomes a grid"}
    })
}

fn sample(word: &str) -> Option<Sample> {
    Some(match word {
        "names" => Sample::Names,
        "emails" => Sample::Emails,
        "companies" => Sample::Companies,
        "cities" => Sample::Cities,
        "dates" => Sample::Dates,
        "prices" => Sample::Prices,
        "numbers" => Sample::Numbers,
        "sentences" => Sample::Sentences,
        _ => return None,
    })
}

fn plan(e: &Editor, ids: &[vds_doc::NodeId], args: &Value, table: &Table) -> EditResult<Vec<(Slot, Source)>> {
    let first = e.table_items(ids, table).first().copied();
    let first = first.ok_or_else(|| EditError::invalid("These layers are no grid, no list and not built alike, or have no text in them."))?;
    let slots: Vec<Slot> = e.data_slots(first).into_iter().filter(|s| !s.picture).collect();
    // Keys that fit nothing are a mistake here, not a reason to guess.
    let guess = if table.names.is_some() { table.by_name(&slots) } else { Some(table.sources(&slots)) };
    let mut sources = guess.unwrap_or_else(|| vec![Source::Keep; slots.len()]);
    let known = || slots.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
    for (list, layer, value) in ["columns", "samples"]
        .into_iter()
        .flat_map(|list| args[list].as_object().into_iter().flatten().map(move |(k, v)| (list, k, v.as_str().unwrap_or_default())))
    {
        let at = slots
            .iter()
            .position(|s| s.name == *layer)
            .ok_or_else(|| EditError::invalid(format!("There is no text layer \"{layer}\". There are: {}.", known())))?;
        sources[at] = if list == "samples" {
            Source::Sample(sample(value).ok_or_else(|| EditError::invalid(format!("\"{value}\" is not a kind of sample words.")))?)
        } else {
            let column = (0..table.columns()).find(|i| table.column_name(*i) == value);
            Source::Column(column.ok_or_else(|| EditError::invalid(format!("The rows have no \"{value}\".")))?)
        };
    }
    if sources.iter().all(|s| *s == Source::Keep) {
        return Err(EditError::invalid(format!("No key of the rows is the name of a text layer. The layers are: {}. Use \"columns\" to match them.", known())));
    }
    Ok(slots.into_iter().zip(sources).collect())
}

fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let ids = find.layers(e, args)?;
    match text(args, "action") {
        "make" => {
            let gap = float(args, "gap").unwrap_or(16.);
            let gap = Vec2::new(gap, float(args, "row_gap").unwrap_or(gap));
            let made = e.repeat(&ids, index(args, "across").unwrap_or(2), index(args, "down").unwrap_or(2), gap)?;
            Ok(Applied::of(vec![made]))
        }
        "set" => {
            let [id] = ids[..] else { return Err(EditError::invalid("Name one grid.")) };
            let across = index(args, "across").or_else(|| e.repeat_of(id).map(|r| r.across)).unwrap_or(1);
            e.set_repeat(id, across, index(args, "count").unwrap_or(1))?;
            Ok(Applied::of(vec![id]))
        }
        _ => {
            let table = match args.get("rows") {
                Some(rows) => Table::parse(&rows.to_string())?,
                None => Table::default(),
            };
            let plan = plan(e, &ids, args, &table)?;
            let done = e.fill_layers(&ids, &plan, &table, args["one_each"] == true, |_| None)?;
            let shown = if e.selection().len() == 1 && args["one_each"] == true { e.selection().to_vec() } else { ids };
            Ok(Applied { count: Some(("filled", done.layers)), ..Applied::of(shown) })
        }
    }
}

fn look(e: &Editor, args: &Value) -> EditResult<Value> {
    let ids = Finder(&Default::default()).layers(e, args)?;
    let items = e.data_items(&ids, 0);
    let slots = items.first().map(|i| e.data_slots(*i)).unwrap_or_default();
    let grid = ids.first().and_then(|id| e.repeat_of(*id));
    Ok(json!({
        "copies": items.len(),
        "across": grid.map(|g| g.across),
        "fields": slots.iter().map(|s| json!({"name": s.name, "kind": if s.picture { "picture" } else { "text" }})).collect::<Vec<_>>()
    }))
}
