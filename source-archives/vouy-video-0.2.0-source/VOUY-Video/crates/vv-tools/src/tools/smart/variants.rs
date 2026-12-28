//! variants_make: one main film with the texts of a table, in several shapes and lengths.

use super::{APPLY, seen, shape_of};
use crate::args::round;
use crate::tools::tables::table_of;
use crate::{Cx, Kind, Out, Stop, ToolDef};
use serde_json::{Value, json};
use vv_ai::reframe::{self, Ask, Version, Words};
use vv_core::{Id, Project, TrackKind};

pub fn tool() -> ToolDef {
    ToolDef {
        name: "variants_make",
        title: "Make versions of a film",
        about: "Copies the main film for each row of texts, shape and length. A column is named after a field of a title (or title.field) or the words it replaces; Version names the row; an empty cell keeps the words. Shorter films leave whole scenes out. A text that does not fit is named and its film not made. Show the list with apply false first. export_batch writes the files.",
        kind: Kind::Edit,
        args: &[
            ("path?", "text", "A CSV or TSV file."),
            ("text?", "text", "Pasted rows with column names."),
            ("shapes?", "texts", "Such as 9:16. Default: as it is."),
            ("seconds?", "numbers", "Lengths at most. Default: whole."),
            ("keep?", "texts", "Scenes, most important first. Default: first and last, then in order."),
            ("sequence?", "id", ""),
            APPLY,
            crate::long::ARG,
        ],
        run,
    }
}

/// A text of the main film that a column can change.
struct Place {
    clip: Id,
    title: String,
    field: String,
    label: String,
    now: String,
}

fn places(p: &Project, main: Id) -> Vec<Place> {
    let mut out: Vec<Place> = vec![];
    let mut groups = vec![];
    for (_, c) in p.sequence(main).into_iter().flat_map(|s| s.clips()).filter(|(t, c)| t.kind == TrackKind::Video && c.enabled) {
        if let Some(m) = &c.made {
            // The layers of a title of several clips share its texts.
            if m.layer.is_some() && let Some(g) = c.group {
                if groups.contains(&g) {
                    continue;
                }
                groups.push(g);
            }
            let known = vv_library::fields(&m.asset);
            for (key, label, _) in known.into_iter().filter(|f| !f.0.starts_with("color")) {
                out.push(Place { clip: c.id, title: c.name.clone(), now: m.fields.get(&key).cloned().unwrap_or_default(), field: key, label });
            }
        } else if let Some(now) = p.title_text(c) {
            out.push(Place { clip: c.id, title: c.name.clone(), field: "text".into(), label: "Text".into(), now });
        }
    }
    out
}

fn find<'a>(all: &'a [Place], column: &str) -> Result<&'a Place, Stop> {
    let same = |a: &str, b: &str| a.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() == b.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let list = || all.iter().take(12).map(|x| format!("'{}.{}' (now '{}')", x.title, x.field, short(&x.now))).collect::<Vec<_>>().join(", ");
    let tests: [&dyn Fn(&Place) -> bool; 4] = [
        &|x| same(column, &format!("{}.{}", x.title, x.field)),
        &|x| same(column, &x.now),
        &|x| same(column, &x.field) || same(column, &x.label),
        &|x| same(column, &x.title),
    ];
    for t in tests {
        let hit: Vec<&Place> = all.iter().filter(|x| t(x)).collect();
        match hit[..] {
            [] => {}
            [one] => return Ok(one),
            _ => return Err(format!("The column '{column}' can mean several texts. Name it as one of these: {}.", list()).into()),
        }
    }
    Err(if all.is_empty() { "The main film has no titles whose words could change.".into() } else { format!("No text in the film is called '{column}'. There are: {}.", list()).into() })
}

fn short(t: &str) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > 32 { t.chars().take(31).chain(['\u{2026}']).collect() } else { t }
}

fn versions(cx: &Cx, p: &Project, main: Id) -> Result<Vec<Version>, Stop> {
    if cx.args.text("path").is_none() && cx.args.text("text").is_none() {
        return Ok(vec![]);
    }
    let table = table_of(cx)?;
    let all = places(p, main);
    let naming = |n: &str| ["version", "variant"].contains(&n.trim().to_lowercase().as_str());
    let named = table.columns.iter().position(|c| naming(&c.name));
    let columns = table.columns.iter().enumerate().filter(|(i, _)| Some(*i) != named).map(|(i, c)| Ok((i, find(&all, &c.name)?))).collect::<Result<Vec<_>, Stop>>()?;
    for (n, (_, a)) in columns.iter().enumerate() {
        if columns[..n].iter().any(|(_, b)| (b.clip, &b.field) == (a.clip, &a.field)) {
            return Err(format!("Two columns change the same text, '{}.{}'.", a.title, a.field).into());
        }
    }
    let mut out: Vec<Version> = vec![];
    for r in &table.rows {
        let cell = |i: usize| r.cells.get(i).map(|c| c.text.trim().to_string()).filter(|t| !t.is_empty());
        let words: Vec<Words> = columns.iter().filter_map(|(i, x)| Some(Words { clip: x.clip, field: x.field.clone(), text: cell(*i)? })).collect();
        let mut name = named.and_then(cell).or_else(|| words.first().map(|w| short(&w.text))).unwrap_or_else(|| format!("Row {}", r.number));
        if out.iter().any(|v| v.name == name) {
            name = format!("{name} ({})", r.number);
        }
        out.push(Version { name, row: r.number, words });
    }
    if out.is_empty() {
        return Err("The table has column names but no rows.".into());
    }
    Ok(out)
}

fn run(cx: &Cx) -> Out {
    let p = cx.project();
    let asked = cx.sequence(&p)?;
    let main = reframe::main_film(&p, asked.id);
    let film = p.sequence(main).ok_or("That sequence does not exist.")?;
    if asked.id != main && cx.args.maybe_id("sequence").is_some() {
        return Err(format!("'{}' is itself a copy, and versions are made from the main film, '{}'. What was changed in the copy would be lost. Give sequence {main} to go on with the main film.", asked.name, film.name).into());
    }
    let from = (asked.id != main).then(|| json!({ "sequence": main, "name": film.name }));
    let side = film.settings.width.min(film.settings.height) as f64;
    let sizes = cx.args.texts("shapes").iter().map(|t| shape_of(t, side)).collect::<Result<Vec<_>, _>>()?;
    let seconds: Vec<f64> = cx.args.read("seconds")?.unwrap_or_default();
    if let Some(bad) = seconds.iter().find(|s| !(1.0..=36_000.0).contains(*s)) {
        return Err(format!("A film cannot be {bad} seconds long. Use 1 to 36000.").into());
    }
    let ask = Ask { versions: versions(cx, &p, main)?, sizes, seconds, keep: cx.args.texts("keep") };
    if ask.versions.is_empty() && ask.sizes.is_empty() && ask.seconds.is_empty() {
        return Err("Say what the versions differ in: a table of texts (path or text), shapes or seconds.".into());
    }
    cx.call.long_running("Making versions");
    seen(cx, main, &ask.sizes)?;
    let p = cx.project();
    let (plan, films, left) = reframe::plan_variants(&p, main, &ask, cx.session().toolbox(), &|part, note| cx.progress(part * 0.9, note))?;
    let left: Vec<Value> = left
        .iter()
        .map(|l| {
            let mut v = json!({ "name": l.name, "why": l.why });
            if l.row > 0 {
                v["row"] = l.row.into();
            }
            if !l.misfits.is_empty() {
                v["lines"] = l.misfits.iter().map(|m| json!({ "title": m.title, "field": m.field, "line": m.line, "why": m.why })).collect();
            }
            v
        })
        .collect();
    let before: Vec<Id> = p.sequences.iter().map(|s| s.id).collect();
    let mut r = cx.offer(plan)?;
    let now = cx.project();
    if let Some(v) = r.structured.as_mut() {
        // The list of films says all that the steps say.
        v.as_object_mut().map(|o| o.remove("steps"));
        let made: Vec<Id> = if v["applied"] == true { now.sequences.iter().filter(|s| !before.contains(&s.id) && !s.title).map(|s| s.id).collect() } else { vec![] };
        v["films"] = films
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let mut o = json!({ "name": f.name, "size": f.size, "seconds": round(f.seconds) });
                if let Some(id) = made.get(i) {
                    o["sequence"] = json!(id);
                }
                if !f.without.is_empty() {
                    o["without"] = json!(f.without);
                }
                o
            })
            .collect();
        if let Some(from) = from {
            v["made_from_main_film"] = from;
        }
        v["count"] = films.len().into();
        v["seconds_in_all"] = json!(round(films.iter().map(|f| f.seconds).sum()));
        v["left_out"] = json!(left);
    }
    Ok(r)
}
