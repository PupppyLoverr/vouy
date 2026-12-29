//! The actions of `design_site` for entries and forms.

use serde_json::{Map, Value, json};
use vds_doc::{SiteField, SiteFieldKind, SiteForm, SiteList, SiteProps};

use super::extra::text;
use super::operation::{Applied, Finder, one_of, target_schema};
use super::scope::Workspace;
use super::site::names;
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::prototype::MAX_URL;
use crate::site::{self, collections};

pub const KINDS: [(&str, Option<SiteFieldKind>); 6] = [
    ("text", Some(SiteFieldKind::Text)),
    ("email", Some(SiteFieldKind::Email)),
    ("long", Some(SiteFieldKind::Long)),
    ("choice", Some(SiteFieldKind::Choice)),
    ("checkbox", Some(SiteFieldKind::Checkbox)),
    ("none", None),
];
pub const METHODS: [(&str, Option<bool>); 3] = [("post", Some(false)), ("get", Some(true)), ("none", None)];

pub fn fields() -> Value {
    let words = |max: usize, what: &str| json!({"type": "string", "maxLength": max, "description": what});
    json!({
        "collection": words(site::MAX_TITLE, "Name of a collection of entries. For entries, without it the list stops being one"),
        "source": words(4096, "A CSV file with names in its first line, or a folder with Markdown files. Entries are stored in the document, read_again reads them anew"),
        "template": target_schema("The frame that every entry has a page from. The pages are below slug"),
        "sort": words(80, "The field that a list is sorted by. The order of the source without it"),
        "descending": {"type": "boolean", "description": "The last entry first"},
        "limit": {"type": "integer", "minimum": 0, "maximum": site::collections::MAX_ENTRIES, "description": "How many entries a list shows. 0 shows all"},
        "text_field": words(80, "The field whose words a text layer shows. body is Markdown. Empty shows its own words again"),
        "picture_field": words(80, "The field with the path of a picture for a rectangle, ellipse or empty frame. Empty takes it away"),
        "link_field": words(80, "The field with an address, or page for the page of the entry. Empty takes it away"),
        "send_to": words(MAX_URL, "Where a form sends the answers: an address with https:// or mailto:. Empty for none yet"),
        "method": one_of(&names(&METHODS), "post sends the answers, get puts them into the address, none makes the form a plain frame again"),
        "kind": one_of(&names(&KINDS), "What people fill in. none makes the field a plain layer again"),
        "label": words(site::MAX_TITLE, "What the field is called. Without it the text in front of the field, or behind a checkbox, is the label"),
        "required": {"type": "boolean", "description": "The form is only sent with an answer"},
        "placeholder": words(site::MAX_TITLE, "An example in the empty field"),
        "options": {"type": "array", "maxItems": site::forms::MAX_OPTIONS, "items": {"type": "string", "minLength": 1, "maxLength": site::MAX_TITLE}, "description": "What a choice offers"}
    })
}

/// The actions that read files: a new collection, a new source for one, and reading it again.
pub fn read(e: &mut Editor, args: &Value, find: &Finder, files: &Workspace) -> EditResult<Applied> {
    let name = text(args, "collection").trim();
    let old = collections::collection(&e.doc, name).map(|c| (c.source.clone(), c.slug.clone(), c.template));
    let again = args["action"] == "read_again";
    let source = match (&old, args["source"].as_str()) {
        (None, _) if again => return Err(EditError::invalid(format!("There is no collection \"{name}\"."))),
        (None, None) => return Err(EditError::invalid("A new collection needs a \"source\", a CSV file or a folder with Markdown files.")),
        (Some((s, ..)), _) if again => Some(s.clone()),
        (_, s) => s.map(String::from),
    };
    let mut out = Applied::default();
    if let Some(source) = source {
        let (place, found) = collections::read_entries(files, &source)?;
        out.notes = found.notes.clone();
        out.count = Some(("entries", found.entries.len()));
        e.set_collection(name, &place, found)?;
    }
    if args.get("slug").is_some() || args.get("template").is_some() {
        let now = collections::collection(&e.doc, name).map(|c| (c.slug.clone(), c.template)).unwrap_or_default();
        let frame = args.get("template").map(|_| find.node_in(e, args, "template")).transpose()?.or(now.1);
        e.set_entry_pages(name, frame, args["slug"].as_str().unwrap_or(&now.0))?;
    }
    Ok(out)
}

fn field(args: &Value, old: SiteField) -> SiteField {
    let word = |key: &str, old: String| args[key].as_str().map_or(old, String::from);
    SiteField {
        kind: KINDS.iter().find(|k| args["kind"] == k.0).and_then(|k| k.1).unwrap_or(old.kind),
        label: word("label", old.label),
        placeholder: word("placeholder", old.placeholder),
        required: args["required"].as_bool().unwrap_or(old.required),
        options: args["options"].as_array().map_or(old.options, |l| l.iter().filter_map(|o| o.as_str().map(String::from)).collect()),
    }
}

pub fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    match text(args, "action") {
        "remove_collection" => {
            e.remove_collection(text(args, "collection"))?;
            Ok(Applied::default())
        }
        "entries" => {
            let ids = find.layers(e, args)?;
            let list = args["collection"].as_str().map(|c| SiteList {
                collection: c.trim().into(),
                sort: text(args, "sort").into(),
                descending: args["descending"] == true,
                limit: args["limit"].as_u64().unwrap_or(0) as u16,
            });
            ids.iter().try_for_each(|id| e.set_site_list(*id, list.clone()))?;
            Ok(Applied::of(ids))
        }
        "bind" => {
            let ids = find.layers(e, args)?;
            let [a, b, c] = ["text_field", "picture_field", "link_field"].map(|k| args[k].as_str());
            if a.or(b).or(c).is_none() {
                return Err(EditError::invalid("Give at least one of \"text_field\", \"picture_field\" and \"link_field\"."));
            }
            e.bind_site(&ids, a, b, c)?;
            Ok(Applied::of(ids))
        }
        "form" => {
            let id = find.node_in(e, args, "id")?;
            let old = site::props_of(&e.doc, id).form.clone().unwrap_or_default();
            let form = match METHODS.iter().find(|m| args["method"] == m.0).map(|m| m.1) {
                Some(None) => None,
                method => Some(SiteForm { action: args["send_to"].as_str().map_or(old.action, String::from), get: method.flatten().unwrap_or(old.get) }),
            };
            e.set_site_form(id, form)?;
            Ok(Applied::of(vec![id]))
        }
        "add_field" => {
            let form = find.node_in(e, args, "id")?;
            if args["kind"] == "none" {
                return Err(EditError::invalid("A new field needs another kind."));
            }
            Ok(Applied::of(vec![e.add_site_field(form, field(args, SiteField::default()))?]))
        }
        _ => {
            let id = find.node_in(e, args, "id")?;
            let old = site::props_of(&e.doc, id).field.clone();
            let new = (args["kind"] != "none").then(|| field(args, old.unwrap_or_else(|| e.guess_site_field(id))));
            e.set_site_field(id, new)?;
            Ok(Applied::of(vec![id]))
        }
    }
}

/// What `list` says about a layer.
pub fn chosen(p: &SiteProps, out: &mut Map<String, Value>) {
    if let Some(l) = &p.list {
        out.insert("entries".into(), json!({"collection": l.collection, "sort": l.sort, "descending": l.descending, "limit": l.limit}));
    }
    for (key, field) in [("text_field", &p.bind.text), ("picture_field", &p.bind.picture), ("link_field", &p.bind.link)] {
        if !field.is_empty() {
            out.insert(key.into(), json!(field));
        }
    }
    if let Some(f) = &p.form {
        out.insert("form".into(), json!({"send_to": f.action, "method": if f.get { "get" } else { "post" }}));
    }
    if let Some(f) = &p.field {
        let kind = KINDS.iter().find(|k| k.1 == Some(f.kind)).map_or("", |k| k.0);
        out.insert("field".into(), json!({"kind": kind, "label": f.label, "required": f.required, "placeholder": f.placeholder, "options": f.options}));
    }
}

pub fn collections(e: &Editor) -> Vec<Value> {
    let one = |c: &vds_doc::SiteCollection| {
        let first: Vec<&str> = c.entries.iter().take(5).map(|e| collections::title_of(c, e)).collect();
        json!({"name": c.name, "source": c.source, "slug": c.slug, "template": c.template.map(|t| t.0), "fields": c.fields, "entries": c.entries.len(), "first": first})
    };
    e.site().collections.iter().map(one).collect()
}
