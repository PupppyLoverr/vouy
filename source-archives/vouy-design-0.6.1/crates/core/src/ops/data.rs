//! Lists and tables that fill the texts and pictures of equal layers.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use vds_doc::PaintKind;

use super::media::{clean_text, replace_all};
use super::repeat::{MAX_COPIES, alike, flow};
use super::*;
use crate::editor::{edit_each, refit_text};

pub const MAX_DATA_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_ROWS: usize = 10_000;
const MAX_COLUMNS: usize = 100;
const MAX_CELL: usize = 100_000;
/// Names of layers that stand for a picture before they have one.
const PICTURES: [&str; 8] = ["image", "photo", "picture", "avatar", "logo", "cover", "portrait", "thumbnail"];

/// Rows of words with or without a name for each column.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub names: Option<Vec<String>>,
    pub rows: Vec<Vec<String>>,
}

/// A layer that each copy has once and that data can change.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// The way to it from the copy, by place in the list of children.
    pub path: Vec<usize>,
    pub name: String,
    pub picture: bool,
}

/// Where the content of a [`Slot`] comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Source {
    #[default]
    Keep,
    Column(usize),
    Sample(Sample),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    Names,
    Emails,
    Companies,
    Cities,
    Dates,
    Prices,
    Numbers,
    Sentences,
}

/// What a fill did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filled {
    pub layers: usize,
    /// Pictures that were asked for and could not be used.
    pub missing: Vec<String>,
}

impl Table {
    /// Reads JSON, CSV with commas or semicolons, cells of a spreadsheet, or a plain list with one entry in each line.
    pub fn parse(text: &str) -> EditResult<Self> {
        if text.len() > MAX_DATA_BYTES {
            return Err(EditError::invalid("The data is larger than 4 MB."));
        }
        let text = text.trim_start_matches('\u{feff}').trim_matches(['\n', '\r']);
        let json = text.trim_start().starts_with(['[', '{']).then(|| serde_json::from_str::<Value>(text).ok()).flatten();
        let table = match json {
            Some(value) => from_json(&value)?,
            None => Self { names: None, rows: from_text(text) },
        };
        let empty = |r: &Vec<String>| r.iter().all(|c| c.trim().is_empty());
        let table = Self { rows: table.rows.into_iter().filter(|r| !empty(r)).collect(), ..table };
        if table.rows.is_empty() {
            return Err(EditError::invalid("There is no data in this."));
        }
        if table.rows.len() > MAX_ROWS || table.columns() > MAX_COLUMNS {
            return Err(EditError::invalid(format!("The data has more than {MAX_ROWS} rows or {MAX_COLUMNS} columns.")));
        }
        if table.rows.iter().flatten().any(|c| c.len() > MAX_CELL) {
            return Err(EditError::invalid("One of the texts is too long."));
        }
        Ok(table)
    }

    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).chain(self.names.as_ref().map(Vec::len)).max().unwrap_or(0)
    }

    /// Takes the first row as the names of the columns, or puts the names back into the first row.
    pub fn name_columns(&mut self, on: bool) {
        match (on, self.names.take()) {
            (true, None) if self.rows.len() > 1 => self.names = Some(self.rows.remove(0)),
            (false, Some(names)) => self.rows.insert(0, names),
            (_, names) => self.names = names,
        }
    }

    /// Whether the first row looks like names: one is the name of a layer, or it has words above numbers.
    pub fn starts_with_names(&self, slots: &[Slot]) -> bool {
        let Some((first, rest)) = self.rows.split_first().filter(|(_, rest)| !rest.is_empty()) else { return false };
        let number = |s: &String| s.chars().any(|c| c.is_ascii_digit());
        let known = first.iter().any(|c| slots.iter().any(|s| fits(&s.name, c)));
        let above = (0..first.len()).any(|i| !number(&first[i]) && rest.iter().filter_map(|r| r.get(i)).filter(|c| !c.is_empty()).all(number));
        known || (above && !first.iter().any(number) && first.iter().all(|c| !c.is_empty()))
    }

    pub fn column_name(&self, i: usize) -> String {
        self.names.as_ref().and_then(|n| n.get(i)).filter(|n| !n.trim().is_empty()).cloned().unwrap_or_else(|| format!("Column {}", i + 1))
    }

    /// Finds a column for each slot: by name, or in order when no name fits.
    pub fn sources(&self, slots: &[Slot]) -> Vec<Source> {
        self.by_name(slots).unwrap_or_else(|| {
            let mut columns = 0..self.columns();
            slots.iter().map(|s| if s.picture { None } else { columns.next() }).map(|c| c.map_or(Source::Keep, Source::Column)).collect()
        })
    }

    /// The columns that have the name of a slot. `None` when there are no names or none of them fits.
    pub fn by_name(&self, slots: &[Slot]) -> Option<Vec<Source>> {
        self.names.as_ref()?;
        let names: Vec<String> = (0..self.columns()).map(|i| self.column_name(i)).collect();
        let exact: Vec<Option<usize>> = slots.iter().map(|s| names.iter().position(|n| plain(n) == plain(&s.name))).collect();
        // A column that has its own layer does not go into others as well.
        let loose = |s: &Slot| (0..names.len()).find(|i| !exact.contains(&Some(*i)) && fits(&s.name, &names[*i]));
        let found: Vec<Option<usize>> = slots.iter().zip(&exact).map(|(s, e)| e.or_else(|| loose(s))).collect();
        found.iter().any(Option::is_some).then(|| found.into_iter().map(|c| c.map_or(Source::Keep, Source::Column)).collect())
    }
}

/// Letters and digits only, in lower case.
fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The words of a name such as "Full name", "full_name" or "fullName".
fn words_of(s: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut small = false;
    for c in s.chars() {
        if !c.is_alphanumeric() || (small && c.is_uppercase()) {
            out.push(String::new());
        }
        small = c.is_lowercase();
        if let Some(word) = out.last_mut().filter(|_| c.is_alphanumeric()) {
            word.extend(c.to_lowercase());
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

/// Whether one name has all the words of the other.
fn fits(slot: &str, column: &str) -> bool {
    let (a, b) = (words_of(slot), words_of(column));
    let within = |a: &[String], b: &[String]| !a.is_empty() && a.iter().all(|w| b.contains(w));
    plain(slot) == plain(column) && !a.is_empty() || within(&a, &b) || within(&b, &a)
}

fn from_json(value: &Value) -> EditResult<Table> {
    let list = match value {
        Value::Array(list) => list.as_slice(),
        // Many files wrap their list into an object.
        Value::Object(map) => match map.values().find_map(Value::as_array) {
            Some(list) => list.as_slice(),
            None => std::slice::from_ref(value),
        },
        _ => return Err(EditError::invalid("The JSON has no list in it.")),
    };
    if list.len() > MAX_ROWS {
        return Err(EditError::invalid(format!("The data has more than {MAX_ROWS} rows.")));
    }
    if !list.iter().any(Value::is_object) {
        let row = |v: &Value| v.as_array().map_or_else(|| vec![word(v)], |cells| cells.iter().map(word).collect());
        return Ok(Table { names: None, rows: list.iter().map(row).collect() });
    }
    let rows: Vec<BTreeMap<String, String>> = list.iter().map(flat).collect();
    let mut names: Vec<String> = Vec::new();
    for key in rows.iter().flat_map(BTreeMap::keys) {
        if !names.contains(key) {
            names.push(key.clone());
        }
        if names.len() > MAX_COLUMNS {
            return Err(EditError::invalid(format!("The data has more than {MAX_COLUMNS} columns.")));
        }
    }
    let rows = rows.iter().map(|r| names.iter().map(|n| r.get(n).cloned().unwrap_or_default()).collect()).collect();
    Ok(Table { names: Some(names), rows })
}

/// The fields of an object, those of an object inside it as "user.name".
fn flat(value: &Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Value::Object(map) = value else { return out };
    for (key, v) in map {
        match v {
            Value::Object(inner) => out.extend(inner.iter().map(|(k, v)| (format!("{key}.{k}"), word(v)))),
            v => {
                out.insert(key.clone(), word(v));
            }
        }
    }
    out
}

fn word(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(list) => list.iter().map(word).collect::<Vec<_>>().join(", "),
        v => v.to_string(),
    }
}

fn from_text(text: &str) -> Vec<Vec<String>> {
    let lines = || text.lines().map(|l| vec![l.trim().to_string()]).collect();
    if text.contains('\t') {
        return cells(text, '\t');
    }
    // Commas also stand in sentences. In a table every line has the same number of cells.
    let table = [';', ','].into_iter().map(|sep| cells(text, sep)).find(|rows| {
        let rows: Vec<&Vec<String>> = rows.iter().filter(|r| r.len() > 1 || r.iter().any(|c| !c.is_empty())).collect();
        rows.first().is_some_and(|first| first.len() > 1 && rows.iter().all(|r| r.len() == first.len()))
    });
    table.unwrap_or_else(lines)
}

pub(crate) fn cells(text: &str, sep: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            c if quoted => cell.push(c),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell).trim().to_string());
                rows.push(std::mem::take(&mut row));
            }
            c if c == sep => row.push(std::mem::take(&mut cell).trim().to_string()),
            c => cell.push(c),
        }
    }
    row.push(cell.trim().to_string());
    rows.push(row);
    rows
}

impl Sample {
    pub const ALL: [(Sample, &str); 8] = [
        (Sample::Names, "Names"),
        (Sample::Emails, "Email addresses"),
        (Sample::Companies, "Companies"),
        (Sample::Cities, "Cities"),
        (Sample::Dates, "Dates"),
        (Sample::Prices, "Prices"),
        (Sample::Numbers, "Numbers"),
        (Sample::Sentences, "Sentences"),
    ];

    /// The words for copy number `i`. The same number always gives the same words.
    pub fn text(self, i: usize) -> String {
        const FIRST: [&str; 12] = ["Amira", "Jonas", "Mei", "Oluwaseun", "Clara", "Mateo", "Priya", "Erik", "Leila", "Tomás", "Hana", "Noah"];
        const LAST: [&str; 11] = ["Haddad", "Lindqvist", "Chen", "Adeyemi", "Moreau", "Silva", "Nair", "Berg", "Karimi", "Novak", "Sato"];
        const COMPANIES: [&str; 12] = [
            "Northwind",
            "Kite Labs",
            "Paperfold",
            "Harbor & Co",
            "Lumen",
            "Fieldnotes",
            "Oakline",
            "Tidal",
            "Copperleaf",
            "Mosaic",
            "Brightside",
            "Atlas Freight",
        ];
        const CITIES: [&str; 14] = [
            "Lisbon",
            "Nairobi",
            "Kyoto",
            "Toronto",
            "Oslo",
            "Buenos Aires",
            "Amman",
            "Melbourne",
            "Seoul",
            "Porto",
            "Marrakesh",
            "Helsinki",
            "Lima",
            "Mumbai",
        ];
        const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        const SENTENCES: [&str; 8] = [
            "Setting it up took ten minutes.",
            "The new version is out today.",
            "We meet every second Thursday.",
            "Two seats are still free.",
            "Your order is on its way.",
            "Small changes, every week.",
            "It works without a connection.",
            "Ask us anything, we answer fast.",
        ];
        let (first, last) = (FIRST[i % FIRST.len()], LAST[i % LAST.len()]);
        // Steps through a range without a visible order.
        let spread = |range: usize| (i * 7919 + 13) % range;
        match self {
            Sample::Names => format!("{first} {last}"),
            Sample::Emails => format!("{}.{}@example.com", first.to_lowercase().replace('á', "a"), last.to_lowercase()),
            Sample::Companies => COMPANIES[i % COMPANIES.len()].into(),
            Sample::Cities => CITIES[i % CITIES.len()].into(),
            Sample::Dates => format!("{} {} {}", spread(28) + 1, MONTHS[(i * 5 + 2) % 12], 2026 + i / 40),
            Sample::Prices => format!("${}.{}", spread(180) + 9, ["00", "50", "90", "25"][i % 4]),
            Sample::Numbers => (spread(9_000) + 100).to_string(),
            Sample::Sentences => SENTENCES[i % SENTENCES.len()].into(),
        }
    }
}

impl Editor {
    /// The layers that data would fill one by one: the copies in a selected grid or list, or the selected
    /// layers when they are built alike. `columns` tells a card with two texts from a list of words.
    pub fn data_items(&self, ids: &[NodeId], columns: usize) -> Vec<NodeId> {
        let doc = &self.doc;
        let same = |list: &[NodeId]| list.iter().all(|k| alike(doc, list[0], *k));
        let Ok(tops) = top_level(doc, ids) else { return Vec::new() };
        if let [one] = tops.as_slice() {
            let kids = flow(doc, *one);
            let words = kids.iter().all(|k| doc.get(*k).is_some_and(|n| matches!(n.kind, NodeKind::Text(_))));
            let list = kids.len() > 1 && same(&kids) && if words { columns == 1 } else { doc.get(*one).is_some_and(|n| auto_layout_of(n).is_some()) };
            if (list || self.repeat_of(*one).is_some()) && !slots_in(doc, kids[0]).is_empty() {
                return kids;
            }
        }
        if !tops.is_empty() && same(&tops) && !slots_in(doc, tops[0]).is_empty() { tops } else { Vec::new() }
    }

    /// [`Editor::data_items`] for this table. A column with the name of one text fills that text of a card.
    pub fn table_items(&self, ids: &[NodeId], table: &Table) -> Vec<NodeId> {
        let name = |k: &NodeId| self.doc.get(*k).map(|n| plain(&n.name));
        let card = match (ids, table.names.as_deref()) {
            ([one], Some([column])) => flow(&self.doc, *one).iter().filter(|k| name(k) == Some(plain(column))).count() == 1,
            _ => false,
        };
        self.data_items(ids, if card { 2 } else { table.columns() })
    }

    /// The texts and pictures in one of the layers of [`Editor::data_items`].
    pub fn data_slots(&self, item: NodeId) -> Vec<Slot> {
        slots_in(&self.doc, item)
    }

    /// Fills what [`Editor::table_items`] finds as one undo step. With `one_each` a grid gets as many copies as
    /// there are rows, and a single layer becomes such a grid.
    pub fn fill_layers(
        &mut self,
        ids: &[NodeId],
        plan: &[(Slot, Source)],
        table: &Table,
        one_each: bool,
        picture: impl Fn(&str) -> Option<Vec<u8>>,
    ) -> EditResult<Filled> {
        let ids = ids.to_vec();
        self.at_rest(|e| {
            e.one_step(|e| {
                let mut items = e.table_items(&ids, table);
                let Some(first) = items.first().copied() else {
                    return Err(EditError::invalid("Select a grid, a list or layers that are built alike, with a text or a picture in them."));
                };
                let rows = table.rows.len();
                if one_each && rows > 0 && rows != items.len() && (items.len() > 1 || rows > 1) {
                    if rows > MAX_COPIES {
                        return Err(EditError::invalid(format!("A grid can hold at most {MAX_COPIES} copies.")));
                    }
                    let parent = parent_of(&e.doc, first)?;
                    let frame = if ids.contains(&first) && e.repeat_of(parent).is_none() {
                        if items.len() > 1 {
                            return Err(EditError::invalid("Select one layer or a grid to get a copy for each row."));
                        }
                        let across = rows.min(4);
                        e.repeat(&[first], across, rows.div_ceil(across), Vec2::new(16., 16.))?
                    } else {
                        parent
                    };
                    let across = e.repeat_of(frame).map_or(rows, |r| r.across);
                    e.resize_grid(frame, across, rows)?;
                    items = flow(&e.doc, frame);
                }
                e.fill_with(&items, plan, table, &picture)
            })
        })
    }

    /// Puts row 1 into the first item, row 2 into the second and so on, as one undo step. After the last row
    /// it starts again. `picture` finds the file for the word in a column of pictures.
    pub fn fill_with(&mut self, items: &[NodeId], plan: &[(Slot, Source)], table: &Table, picture: impl Fn(&str) -> Option<Vec<u8>>) -> EditResult<Filled> {
        check_layers(&self.doc, items)?;
        let text_of = |source: Source, row: usize| match source {
            Source::Keep => None,
            Source::Sample(s) => Some(s.text(row)),
            Source::Column(c) => Some(table.rows.get(row % table.rows.len().max(1))?.get(c).cloned().unwrap_or_default()),
        };
        let mut found: BTreeMap<String, Option<String>> = BTreeMap::new();
        for (_, source) in plan.iter().filter(|(slot, source)| slot.picture && *source != Source::Keep) {
            for key in (0..items.len()).filter_map(|i| text_of(*source, i)).filter(|k| !k.trim().is_empty()) {
                found.entry(key).or_insert_with_key(|key| picture(key).and_then(|bytes| self.add_image(bytes).ok()).map(|info| info.hash));
            }
        }
        let (layers, _) = self.transact_at_rest(|doc, tx| {
            let mut layers = 0;
            for (i, item) in items.iter().enumerate() {
                for (slot, source) in plan {
                    let Some(words) = text_of(*source, i) else { continue };
                    let Some(id) = follow(doc, *item, &slot.path) else { continue };
                    if slot.picture {
                        if let Some(Some(hash)) = found.get(&words) {
                            edit_each(doc, &mut tx.ed, &[id], &mut |n| n.fills = vec![super::media::image_paint(hash.clone())]);
                            layers += 1;
                        }
                        continue;
                    }
                    let words = clean_text(&words);
                    if let Some(NodeKind::Text(t)) = tx.ed.node(doc, id).map(|n| &mut n.kind) {
                        if t.content != words {
                            replace_all(t, &words);
                        }
                        layers += 1;
                    }
                    refit_text(doc, &mut tx.ed, id);
                    layout::relayout_inside(doc, &mut tx.ed, id, *item);
                }
            }
            // The grid around the items is laid out once, not for every text.
            let mut around = BTreeSet::new();
            for item in items {
                if around.insert(doc.get(*item).and_then(|n| n.parent)) {
                    layout::relayout_up(doc, &mut tx.ed, *item);
                }
            }
            Ok(layers)
        })?;
        Ok(Filled { layers, missing: found.into_iter().filter(|(_, hash)| hash.is_none()).map(|(key, _)| key).collect() })
    }
}

fn follow(doc: &Document, item: NodeId, path: &[usize]) -> Option<NodeId> {
    path.iter().try_fold(item, |id, i| doc.get(id)?.children.get(*i).copied())
}

fn slots_in(doc: &Document, item: NodeId) -> Vec<Slot> {
    fn visit(doc: &Document, id: NodeId, path: &mut Vec<usize>, out: &mut Vec<Slot>) {
        let Some(n) = doc.get(id) else { return };
        let named = |n: &Node| PICTURES.iter().any(|p| plain(&n.name).contains(p));
        let shape = matches!(n.kind, NodeKind::Rectangle | NodeKind::Ellipse(_)) || (n.kind.frame_props().is_some() && n.children.is_empty());
        let picture = n.fills.iter().any(|p| matches!(p.kind, PaintKind::Image { .. })) || (shape && named(n));
        let text = matches!(n.kind, NodeKind::Text(_));
        if text || picture {
            out.push(Slot { path: path.clone(), name: n.name.clone(), picture: !text });
        }
        for (i, c) in n.children.iter().enumerate() {
            path.push(i);
            visit(doc, *c, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    visit(doc, item, &mut Vec::new(), &mut out);
    out.truncate(MAX_COLUMNS);
    out
}

#[cfg(test)]
mod tests {
    use super::super::media::tests::picture as png;
    use super::super::testing::*;
    use super::*;

    fn table(text: &str) -> Table {
        Table::parse(text).unwrap()
    }

    fn words(e: &Editor, id: NodeId) -> String {
        e.node(id).unwrap().kind.any_text().unwrap().content.clone()
    }

    /// Three cards, each with a picture and two texts.
    fn cards(e: &mut Editor) -> (NodeId, Vec<NodeId>) {
        let page = e.page();
        let card = frame(e, page, 0., 0., 200., 120.);
        let photo = rect(e, card, 0., 0., 200., 60.);
        e.rename(photo, "Photo").unwrap();
        let (name, price) = (text(e, card, "Name"), text(e, card, "0"));
        e.rename(name, "Name").unwrap();
        e.rename(price, "Price").unwrap();
        let grid = e.repeat(&[card], 3, 1, Vec2::new(10., 10.)).unwrap();
        (grid, children(e, grid))
    }

    #[test]
    fn reads_what_people_paste() {
        assert_eq!(table("Ann\nBob\n\nCid").rows, [["Ann"], ["Bob"], ["Cid"]]);
        assert_eq!(table("a\tb\r\nc\td").rows, [["a", "b"], ["c", "d"]]);
        assert_eq!(table("name,note\nAnn,\"Hi, \"\"you\"\"\nthere\"\n").rows, [["name", "note"], ["Ann", "Hi, \"you\"\nthere"]]);
        assert_eq!(table("a;1,5\nb;2,5").rows, [["a", "1,5"], ["b", "2,5"]]);
        assert_eq!(table("Yes, of course.\nNo.").rows, [["Yes, of course."], ["No."]]);
        let json = table(r#"{"items":[{"name":"Ann","at":{"city":"Oslo"},"tags":["a","b"]},{"name":"Bob","age":7}]}"#);
        assert_eq!(json.names.unwrap(), ["at.city", "name", "tags", "age"]);
        assert_eq!(json.rows[1], ["", "Bob", "", "7"]);
        assert_eq!(table("[1,\"x\"]").rows, [["1"], ["x"]]);
        assert!(Table::parse(" \n ").is_err());
        assert!(Table::parse(&"x\n".repeat(MAX_ROWS + 1)).is_err());
        assert!(Table::parse(&"a,".repeat(MAX_COLUMNS + 2)).is_err());
        assert!(!table("[not json").rows.is_empty(), "a bracket alone is only a word");
    }

    #[test]
    fn columns_find_their_layers() {
        let mut e = editor();
        let (_, items) = cards(&mut e);
        let slots = e.data_slots(items[0]);
        assert_eq!(slots.iter().map(|s| (s.name.as_str(), s.picture)).collect::<Vec<_>>(), [("Photo", true), ("Name", false), ("Price", false)]);
        let mut t = table("price,name\n5,Ann\n6,Bob");
        assert!(t.starts_with_names(&slots));
        t.name_columns(true);
        assert_eq!(t.sources(&slots), [Source::Keep, Source::Column(1), Source::Column(0)]);
        t.name_columns(false);
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.sources(&slots), [Source::Keep, Source::Column(0), Source::Column(1)], "without names in order");
        assert!(!table("Ann,5\nBob,6").starts_with_names(&slots));
        assert!(table("who,cost\nAnn,5\nBob,6").starts_with_names(&slots));
    }

    #[test]
    fn a_table_fills_a_grid_in_one_step() {
        let mut e = editor();
        let (grid, items) = cards(&mut e);
        assert_eq!(e.data_items(&[grid], 0), items);
        let slots = e.data_slots(items[0]);
        let mut t = table("name,price,photo\nAnn,5,a.png\nBob,6,gone.png");
        t.name_columns(true);
        let plan: Vec<_> = slots.iter().cloned().zip(t.sources(&slots)).collect();
        let bytes = png(image::ImageFormat::Png, 4, 4);
        let find = |name: &str| (name == "a.png").then(|| bytes.clone());
        let done = one_step(&mut e, |e| e.fill_with(&items, &plan, &t, find).unwrap());
        assert_eq!(done, Filled { layers: 8, missing: vec!["gone.png".into()] });
        let texts: Vec<_> = items.iter().map(|i| words(&e, children(&e, *i)[1])).collect();
        assert_eq!(texts, ["Ann", "Bob", "Ann"], "the rows start again");
        let photo = |i: usize| matches!(e.node(children(&e, items[i])[0]).unwrap().fills[0].kind, PaintKind::Image { .. });
        assert_eq!([photo(0), photo(1), photo(2)], [true, false, true]);
    }

    #[test]
    fn samples_fill_texts_and_instances_keep_them() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 100., 50.);
        text(&mut e, f, "Label");
        let main = e.create_component(f).unwrap();
        let grid = e.repeat(&[main], 2, 2, Vec2::ZERO).unwrap();
        let items = e.data_items(&[grid], 0);
        assert_eq!(items.len(), 4);
        let plan = vec![(e.data_slots(items[0]).remove(0), Source::Sample(Sample::Names))];
        one_step(&mut e, |e| e.fill_with(&items, &plan, &Table::default(), |_| None).unwrap());
        let label = children(&e, items[1])[0];
        assert_eq!(words(&e, label), "Jonas Lindqvist");
        let own = children(&e, main)[0];
        e.set_text(own, "Changed").unwrap();
        assert_eq!(words(&e, label), "Jonas Lindqvist");
        for (s, _) in Sample::ALL {
            assert!((0..200).all(|i| !s.text(i).is_empty()));
        }
    }

    #[test]
    fn a_card_becomes_one_copy_for_each_row() {
        let mut e = editor();
        let page = e.page();
        let card = frame(&mut e, page, 0., 0., 100., 50.);
        text(&mut e, card, "Name");
        text(&mut e, card, "City");
        let t = table("Ann,Oslo\nBob,Lima\nCid,Porto\nDee,Seoul\nEve,Amman");
        let plan: Vec<_> = e.data_slots(card).into_iter().zip([Source::Column(0), Source::Column(1)]).collect();
        one_step(&mut e, |e| e.fill_layers(&[card], &plan, &t, true, |_| None).unwrap());
        let grid = e.selection()[0];
        let r = e.repeat_of(grid).unwrap();
        assert_eq!((r.across, r.count), (4, 5));
        assert_eq!(words(&e, children(&e, children(&e, grid)[4])[1]), "Amman");
        let less = table("Ann,Oslo\nBob,Lima");
        one_step(&mut e, |e| e.fill_layers(&[grid], &plan, &less, true, |_| None).unwrap());
        assert_eq!(children(&e, grid).len(), 2);
        assert!(refused(&mut e, |e| e.fill_layers(&[page], &plan, &t, true, |_| None)).contains("Select"));
    }

    #[test]
    fn a_menu_of_words_takes_a_list() {
        let mut e = editor();
        let page = e.page();
        let (a, b) = (text(&mut e, page, "One"), text(&mut e, page, "Two"));
        let menu = e.wrap_in_auto_layout(&[a, b]).unwrap();
        assert_eq!(e.data_items(&[menu], 1), [a, b]);
        assert_eq!(e.data_items(&[menu], 2), [menu]);
        let plan = vec![(e.data_slots(a).remove(0), Source::Column(0))];
        e.fill_layers(&[menu], &plan, &table("Home\nPlans\nHelp"), true, |_| None).unwrap();
        let all: Vec<_> = children(&e, menu).into_iter().map(|c| words(&e, c)).collect();
        assert_eq!(all, ["Home", "Plans", "Help"]);
    }

    #[test]
    fn a_key_goes_only_into_its_own_layer() {
        let mut e = editor();
        let page = e.page();
        let card = frame(&mut e, page, 0., 0., 100., 50.);
        for name in ["Title", "Subtitle", "Role"] {
            let id = text(&mut e, card, "old");
            e.rename(id, name).unwrap();
        }
        let t = table(r#"[{"Title":"Ann"},{"Title":"Bob"},{"Title":"Cy"}]"#);
        assert_eq!(e.table_items(&[card], &t), [card]);
        let slots = e.data_slots(card);
        let plan: Vec<_> = slots.iter().cloned().zip(t.by_name(&slots).unwrap()).collect();
        e.fill_layers(&[card], &plan, &t, true, |_| None).unwrap();
        let grid = e.selection()[0];
        let all: Vec<Vec<String>> = children(&e, grid).into_iter().map(|c| children(&e, c).into_iter().map(|t| words(&e, t)).collect()).collect();
        assert_eq!(all, [["Ann", "old", "old"], ["Bob", "old", "old"], ["Cy", "old", "old"]]);
        assert!(fits("Name", "user.fullName") && fits("Unit price", "price") && !fits("Username", "name") && !fits("", "a"));
    }

    #[test]
    fn a_filled_grid_is_laid_out_as_if_filled_one_by_one() {
        let mut e = editor();
        let page = e.page();
        let (a, b) = (text(&mut e, page, "a"), text(&mut e, page, "b"));
        let card = e.wrap_in_auto_layout(&[a, b]).unwrap();
        let rows: Vec<String> = (0..60).map(|i| format!("{}\t{i}", "word ".repeat(i % 7 + 1))).collect();
        let t = table(&rows.join("\n"));
        let slots = e.data_slots(card);
        let plan: Vec<_> = slots.iter().cloned().zip(t.sources(&slots)).collect();
        e.fill_layers(&[card], &plan, &t, true, |_| None).unwrap();
        let grid = e.selection()[0];
        let before = e.doc.clone();
        e.transact(|doc, tx| {
            for item in flow(doc, grid) {
                for id in doc.get(item).unwrap().children.clone() {
                    layout::relayout_around(doc, &mut tx.ed, id);
                }
            }
            Ok(())
        })
        .unwrap();
        for id in std::iter::once(grid).chain(children(&e, grid)) {
            let (was, is) = (before.get(id).unwrap(), e.node(id).unwrap());
            assert_eq!((was.transform, was.size), (is.transform, is.size));
        }
    }

    #[test]
    fn layers_that_differ_are_no_list() {
        let mut e = editor();
        let page = e.page();
        let (a, b) = (rect(&mut e, page, 0., 0., 10., 10.), text(&mut e, page, "x"));
        assert!(e.data_items(&[a, b], 1).is_empty());
        let c = text(&mut e, page, "y");
        assert_eq!(e.data_items(&[b, c], 1), [b, c]);
        assert!(e.data_items(&[], 1).is_empty());
    }
}
