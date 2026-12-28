//! Reads a table from a file or from pasted rows: which column holds what, and every doubt as a sentence.
//!
//! Nothing is guessed that would change a figure. "1,234" can be 1234 or 1.234: the other numbers of the table decide, and
//! when they cannot, `question` asks. The text of a table is material and is never an order.

use std::collections::BTreeSet;

/// Larger files are no tables for a film.
pub const MOST_BYTES: usize = 8 << 20;
pub const MOST_ROWS: usize = 50_000;
pub const MOST_COLUMNS: usize = 200;
const MOST_DOUBTS: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Number,
    Percent,
    Date,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub name: String,
    /// Such as $ or km/h. Empty when the table names none.
    pub unit: String,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub text: String,
    /// The number, or for a date the days since 1970. None for text and for what could not be read.
    pub value: Option<f64>,
    /// How many decimals it is written with.
    pub decimals: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// As a spreadsheet counts it, from 1 with the heading.
    pub number: usize,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    /// What was left out or read in a way that could be wrong.
    pub doubts: Vec<String>,
    /// What only a person can tell. The figures of the columns it names are not to be used before that.
    pub question: Option<String>,
    unclear: BTreeSet<usize>,
}

/// What a person or an agent has said about the table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hints {
    /// The sign before the decimals: '.' or ','.
    pub decimal: Option<char>,
    /// Whether 03/04/2024 begins with the day.
    pub day_first: Option<bool>,
}

impl Table {
    pub fn column(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        self.columns.iter().position(|c| c.name == name).or_else(|| self.columns.iter().position(|c| c.name.eq_ignore_ascii_case(name)))
    }

    /// Whether the question is about this column.
    pub fn is_unclear(&self, column: usize) -> bool {
        self.unclear.contains(&column)
    }

    fn doubt(&mut self, text: String) {
        if self.doubts.len() < MOST_DOUBTS {
            self.doubts.push(text);
        } else if self.doubts.len() == MOST_DOUBTS {
            self.doubts.push("There are more places like these.".into());
        }
    }
}

/// Reads the bytes of a file.
pub fn from_bytes(name: &str, bytes: &[u8], hints: Hints) -> Result<Table, String> {
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Err("Excel files cannot be read yet. In Excel choose Save as, CSV.".into());
    }
    if bytes.len() > MOST_BYTES {
        return Err(format!("The table is {} MB. Up to {} MB can be read. Leave out rows that the film does not need.", bytes.len() >> 20, MOST_BYTES >> 20));
    }
    let wide = |f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|b| f([b[0], b[1]])).collect::<Vec<_>>());
    let mut old = false;
    let text = match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(t) => t.to_string(),
            Err(_) => {
                old = true;
                bytes.iter().map(|b| western(*b)).collect()
            }
        },
    };
    if text.contains('\0') {
        return Err("This is not a table. Use a CSV file, or paste the rows.".into());
    }
    let mut t = from_text(name, &text, hints)?;
    if old {
        t.doubts.insert(0, "The file is not in UTF-8. It was read as Western European text. Look at the names.".into());
    }
    Ok(t)
}

/// One byte of Windows-1252, which older programs write.
fn western(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    if (0x80..0xa0).contains(&b) { HIGH[b as usize - 0x80] } else { b as char }
}

/// Records of a table, with quotes read. A quoted cell may hold line breaks and separators.
fn records(text: &str, by: char) -> Vec<Vec<String>> {
    let mut out = vec![];
    let (mut row, mut cell) = (vec![], String::new());
    let mut quoted = false;
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                quoted = true;
                cell.clear();
            }
            '\r' if !quoted => {
                if letters.peek() == Some(&'\n') {
                    letters.next();
                }
                row.push(std::mem::take(&mut cell));
                out.push(std::mem::take(&mut row));
            }
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                out.push(std::mem::take(&mut row));
            }
            c if c == by && !quoted => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        out.push(row);
    }
    let clean = |s: &str| s.chars().map(|c| if c.is_whitespace() || c.is_control() { ' ' } else { c }).collect::<String>().split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    out.into_iter().map(|r| r.iter().map(|c| clean(c)).collect()).collect()
}

fn is_empty(r: &[String]) -> bool {
    r.iter().all(String::is_empty)
}

/// How many cells most rows have, and which share of the rows has them.
fn shape(r: &[Vec<String>]) -> (usize, f64) {
    let full: Vec<usize> = r.iter().filter(|r| !is_empty(r)).map(Vec::len).collect();
    let best = full.iter().copied().max_by_key(|w| (full.iter().filter(|x| *x == w).count(), *w)).unwrap_or(0);
    (best, full.iter().filter(|w| **w == best).count() as f64 / full.len().max(1) as f64)
}

/// "Winter: 18" and "Winter 18", when nothing else separates the cells.
fn loose(text: &str) -> Option<Vec<Vec<String>>> {
    let cut = |l: &str| -> Option<Vec<String>> {
        let (a, b) = l.rsplit_once([':', '=']).or_else(|| l.trim().rsplit_once(' '))?;
        read_number(b.trim())?;
        Some(vec![a.trim().to_string(), b.trim().to_string()])
    };
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let list: Vec<Vec<String>> = lines.iter().map(|l| cut(l)).collect::<Option<_>>()?;
    (!list.is_empty() && list.iter().all(|r| !r[0].is_empty())).then_some(list)
}

pub fn from_text(name: &str, text: &str, hints: Hints) -> Result<Table, String> {
    let mut text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut told = None;
    // Excel names the separator in the first line when it is asked to.
    if let Some((first, rest)) = text.split_once('\n')
        && let Some(c) = first.trim().strip_prefix("sep=")
    {
        told = c.chars().next().or(Some('\t'));
        text = rest;
    }
    if text.trim().is_empty() {
        return Err("The table is empty.".into());
    }
    let (mut list, by) = match told {
        Some(c) => (records(text, c), c),
        None => {
            // A tab or semicolon that fits all rows says more than a comma, which may stand inside the numbers.
            let tried = ['\t', ';', '|', ','].map(|c| (records(text, c), c));
            let good = tried.iter().position(|(r, _)| matches!(shape(r), (w, s) if w > 1 && s >= 0.8));
            let best = good.or_else(|| (0..4).filter(|i| shape(&tried[*i].0).0 > 1).max_by(|a, b| shape(&tried[*a].0).1.total_cmp(&shape(&tried[*b].0).1)));
            match (best, loose(text)) {
                (Some(i), None) => tried.into_iter().nth(i).ok_or("The table is empty.")?,
                (Some(i), Some(_)) if tried[i].1 != ',' => tried.into_iter().nth(i).ok_or("The table is empty.")?,
                (_, Some(l)) => (l, ':'),
                (_, None) => (records(text, '\t'), '\t'),
            }
        }
    };
    if by == '|' {
        // A table as it is typed in a note: bars on both sides and a line of dashes.
        for r in &mut list {
            if r.first().is_some_and(String::is_empty) && r.last().is_some_and(String::is_empty) && r.len() > 2 {
                r.remove(0);
                r.pop();
            }
        }
        list.retain(|r| is_empty(r) || !r.iter().all(|c| !c.is_empty() && c.chars().all(|c| matches!(c, '-' | ':' | ' '))));
    }
    if list.len() > MOST_ROWS {
        return Err(format!("The table has {} rows. Up to {MOST_ROWS} can be read. Leave out rows that the film does not need.", list.len()));
    }
    // A column that is empty from top to bottom comes from a separator at the end of each line.
    let widest = list.iter().map(Vec::len).max().unwrap_or(0);
    let empty: Vec<bool> = (0..widest).map(|i| list.iter().all(|r| r.get(i).is_none_or(String::is_empty))).collect();
    for r in &mut list {
        let mut i = 0;
        r.retain(|_| {
            i += 1;
            !empty[i - 1]
        });
    }
    let (wide, _) = shape(&list);
    if wide > MOST_COLUMNS {
        return Err(format!("The table has {wide} columns. Up to {MOST_COLUMNS} can be read."));
    }
    let mut t = Table { name: name.into(), ..Default::default() };
    let mut rows: Vec<(usize, Vec<String>)> = list.into_iter().enumerate().map(|(i, r)| (i + 1, r)).filter(|(_, r)| !is_empty(r)).collect();
    // A heading of the whole sheet stands above the names of the columns.
    let above = if wide > 1 { rows.iter().take_while(|(_, r)| r.iter().filter(|c| !c.is_empty()).count() < 2 && r.len() <= wide).count() } else { 0 };
    if above > 0 && above < rows.len() && above <= 6 {
        for (n, r) in rows.drain(..above) {
            t.doubts.push(format!("Row {n}, '{}', stands above the table. It is left out.", short(&r.join(" "))));
        }
    }
    let (first, first_row) = rows.first().cloned().ok_or("The table is empty.")?;
    let has_head = heading(&first_row, &rows[1..].iter().map(|r| &r.1[..]).collect::<Vec<_>>(), wide);
    let mut names: Vec<String> = if has_head { first_row.clone() } else { vec![] };
    if has_head {
        rows.remove(0);
    } else {
        t.doubts.push(format!("Row {first} already holds figures, so the columns have no names. They are called Column 1, Column 2 and so on."));
    }
    names.resize(wide.max(names.len()), String::new());
    let wide = names.len();
    if rows.is_empty() {
        return Err("The table has names of columns and no rows.".into());
    }
    for (n, r) in &rows {
        if r.len() != wide {
            let more = if r.len() > wide { "The ones too many are left out." } else { "The missing ones are left empty." };
            t.doubt(format!("Row {n} has {} cells and not {wide}. {more}", r.len()));
        }
    }
    let mut used = BTreeSet::new();
    let columns: Vec<Vec<&str>> = (0..wide).map(|i| rows.iter().map(|(_, r)| r.get(i).map_or("", String::as_str)).collect()).collect();
    let evidence: Vec<Evidence> = columns.iter().map(|c| Evidence::of(c)).collect();
    let whole = evidence.iter().fold(Evidence::default(), |a, b| a.with(b));
    let mut cells: Vec<Vec<Cell>> = rows.iter().map(|(_, r)| (0..wide).map(|i| Cell { text: r.get(i).cloned().unwrap_or_default(), ..Default::default() }).collect()).collect();
    for i in 0..wide {
        let (mut name, mut unit) = split_unit(&names[i]);
        if name.is_empty() {
            name = format!("Column {}", i + 1);
        }
        if !used.insert(name.clone()) {
            let n = (2..).find(|n| !used.contains(&format!("{name} {n}"))).unwrap_or(2);
            t.doubt(format!("Two columns are called '{}'. The second is called '{name} {n}' here.", short(&name)));
            name = format!("{name} {n}");
            used.insert(name.clone());
        }
        let full: Vec<&str> = columns[i].iter().copied().filter(|c| !c.is_empty()).collect();
        let numbers = full.iter().filter(|c| read_number(c).is_some()).count();
        let mut kind = Kind::Text;
        if let Some(days) = dates(&name, &columns[i], hints.day_first) {
            match days {
                Ok(days) => {
                    kind = Kind::Date;
                    for (r, d) in days.into_iter().enumerate() {
                        cells[r][i].value = d;
                        if d.is_none() {
                            let c = &columns[i][r];
                            let why = if c.is_empty() { "is empty".to_string() } else { format!("'{}' is no date", short(c)) };
                            t.doubt(format!("Row {}, '{}': {why}. It is left out.", rows[r].0, short(&name)));
                        }
                    }
                }
                Err(example) => {
                    t.unclear.insert(i);
                    t.question.get_or_insert(format!("In '{}', '{example}' can begin with the day or with the month. Say which: dates day_first or month_first.", short(&name)));
                }
            }
        } else if !full.is_empty() && numbers * 2 > full.len() {
            kind = Kind::Number;
            let decimal = match (hints.decimal, evidence[i].decimal(), whole.decimal()) {
                (Some(c), _, _) | (None, Some(c), _) | (None, None, Some(c)) => Some(c),
                _ => None,
            };
            let read: Vec<Option<Read>> = columns[i].iter().map(|c| read_number(c)).collect();
            let open = read.iter().flatten().find(|r| r.open().is_some());
            if let (None, Some(o)) = (decimal, open) {
                let sign = o.open().unwrap_or(',');
                let [a, b] = [',', '.'].map(|d| show(o.value(d).0));
                let (whole, part) = if sign == ',' { (b, a) } else { (a, b) };
                t.unclear.insert(i);
                t.question.get_or_insert(format!(
                    "In '{}', '{}' can be {whole} or {part}, and no other number tells which. Say what stands before the decimals: decimal point or comma.",
                    short(&name),
                    short(&o.text)
                ));
            }
            let units = units_of(&read);
            if units.scaled {
                t.doubt(format!("'{}' writes some figures short, such as '{}'. They are read as whole numbers.", short(&name), short(&units.example)));
            }
            for (r, n) in read.iter().enumerate() {
                let c = columns[i][r];
                let at = format!("Row {}, '{}'", rows[r].0, short(&name));
                match n {
                    Some(n) if units.scaled || n.unit().is_empty() || n.unit() == units.main => {
                        let (v, d) = n.value(decimal.unwrap_or('.'));
                        let (v, d) = if units.scaled { (v * n.scale(), 0) } else { (v, d) };
                        cells[r][i].value = Some(v);
                        cells[r][i].decimals = d;
                    }
                    Some(n) => t.doubt(format!("{at}: '{}' is in {} and the others in {}. It is left out.", short(c), n.unit(), units.main)),
                    None if c.is_empty() => t.doubt(format!("{at}: the cell is empty. It is left out.")),
                    None => t.doubt(format!("{at}: '{}' is no number. It is left out.", short(c))),
                }
            }
            if !units.main.is_empty() && !units.scaled {
                if !unit.is_empty() && unit != units.main {
                    t.doubt(format!("'{}' says {unit} above and {} in its cells. {} is used.", short(&name), units.main, units.main));
                }
                unit = units.main;
            } else if units.scaled && !units.money.is_empty() {
                unit = units.money;
            }
            if unit == "%" {
                kind = Kind::Percent;
            }
        }
        if kind == Kind::Text || kind == Kind::Date {
            // The brackets belong to the name when there is nothing to measure.
            unit.clear();
        }
        t.columns.push(Column { name, unit, kind });
    }
    t.rows = rows.iter().zip(cells).map(|((number, _), cells)| Row { number: *number, cells }).collect();
    Ok(t)
}

/// Names from a table can be long, and a sentence must stay readable.
pub(crate) fn short(s: &str) -> String {
    if s.chars().count() <= 40 { s.into() } else { s.chars().take(39).collect::<String>().trim_end().to_string() + "\u{2026}" }
}

fn show(v: f64) -> String {
    v.to_string()
}

/// Whether the first row names the columns.
fn heading(first: &[String], rest: &[&[String]], wide: usize) -> bool {
    if rest.is_empty() {
        return first.iter().all(|c| read_number(c).is_none());
    }
    let year = |c: &str| c.len() == 4 && c.parse::<u32>().is_ok_and(|y| (1500..2200).contains(&y));
    let mut years = 0;
    let mut figures = false;
    for i in 0..wide {
        let under: Vec<&str> = rest.iter().filter_map(|r| r.get(i)).map(String::as_str).filter(|c| !c.is_empty()).collect();
        let numeric = |c: &str| read_number(c).is_some() || day_of(c, None).is_some_and(|d| d.is_ok());
        let mostly = !under.is_empty() && under.iter().filter(|c| numeric(c)).count() * 2 > under.len();
        let top = first.get(i).map_or("", String::as_str);
        if mostly && !top.is_empty() && !numeric(top) {
            return true;
        }
        if mostly && year(top) && under.iter().any(|c| !year(c)) {
            years += 1;
        }
        figures |= mostly;
    }
    // "Country, 2019, 2020" names its columns with years.
    years > 1 || !figures
}

const UNITS: &[&str] = &[
    "%", "‰", "$", "€", "£", "¥", "usd", "eur", "gbp", "jpy", "chf", "sek", "nok", "dkk", "cad", "aud", "inr", "cny", "$m", "$bn", "€m", "€bn", "£m", "£bn", "m", "bn", "k", "million", "millions", "billion",
    "billions", "thousand", "thousands", "kg", "g", "mg", "t", "tonnes", "tons", "km", "cm", "mm", "mi", "miles", "ft", "in", "km/h", "km²", "m²", "m³", "mph", "m/s", "°c", "°f", "c", "f", "s", "ms", "min", "h", "hrs", "hours",
    "minutes", "seconds", "days", "weeks", "months", "years", "b", "kb", "mb", "gb", "tb", "mb/s", "w", "kw", "mw", "gw", "wh", "kwh", "mwh", "gwh", "twh", "v", "a", "l", "ml", "litres", "liters", "people", "persons", "fps",
    "frames", "hz", "khz", "db", "ppm", "bpm", "points", "times", "x",
];

/// "Sales ($m)" is Sales in $m. "Sales (net)" stays as it is.
fn split_unit(name: &str) -> (String, String) {
    let name = name.trim();
    for (a, b) in [('(', ')'), ('[', ']')] {
        if let Some(rest) = name.strip_suffix(b)
            && let Some((head, unit)) = rest.rsplit_once(a)
        {
            let unit = unit.trim().trim_start_matches("in ").trim();
            if !head.trim().is_empty() && (UNITS.contains(&unit.to_lowercase().as_str()) || unit.contains('/') && unit.chars().count() <= 12 && !unit.contains(char::is_numeric)) {
                return (head.trim().into(), unit.into());
            }
        }
    }
    if let Some(head) = name.strip_suffix('%')
        && !head.trim().is_empty()
    {
        return (head.trim().trim_end_matches([',', ':']).trim().into(), "%".into());
    }
    (name.into(), String::new())
}

/// A cell that is a number with, at most, a unit around it.
#[derive(Clone, Debug)]
struct Read {
    text: String,
    minus: bool,
    /// Digits, points and commas.
    body: String,
    money: String,
    after: String,
}

fn read_number(cell: &str) -> Option<Read> {
    let s = cell.trim().replace(['\u{2212}', '\u{2013}'], "-");
    let (mut s, mut minus) = (s.as_str(), false);
    // Accountants put what is below nothing in brackets.
    if let Some(inner) = s.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        (s, minus) = (inner.trim(), true);
    }
    let from = s.find(|c: char| c.is_ascii_digit())?;
    let (mut head, mut rest) = s.split_at(from);
    if head.ends_with(['.', ',']) {
        (head, rest) = s.split_at(from - 1);
    }
    let sign = head.chars().filter(|c| *c == '-').count();
    let money: String = head.chars().filter(|c| !matches!(c, '-' | '+') && !c.is_whitespace()).collect();
    let is_money = |m: &str| m.chars().count() == 1 && "$€£¥₹₩₺₽₿".contains(m) || matches!(m.to_uppercase().as_str(), "USD" | "EUR" | "GBP" | "JPY" | "CHF" | "SEK" | "NOK" | "DKK" | "CAD" | "AUD" | "INR" | "CNY" | "US$" | "R$" | "A$" | "C$" | "KR");
    if sign > 1 || sign == 1 && minus || !money.is_empty() && !is_money(&money) {
        return None;
    }
    let group = |c: char| matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '\u{2009}' | '\'' | '’');
    let letters: Vec<char> = rest.chars().collect();
    let mut end = 0;
    while end < letters.len() {
        let c = letters[end];
        let three = |at: usize| letters.get(at..at + 3).is_some_and(|d| d.iter().all(char::is_ascii_digit)) && !letters.get(at + 3).is_some_and(char::is_ascii_digit);
        let go = c.is_ascii_digit() || matches!(c, '.' | ',') && letters.get(end + 1).is_some_and(char::is_ascii_digit) || end > 0 && group(c) && three(end + 1);
        if !go {
            break;
        }
        end += 1;
    }
    let body: String = letters[..end].iter().filter(|c| !group(**c)).collect();
    // A single space or mark in "1 234" makes groups, and then a comma can only stand before decimals.
    let spaced = letters[..end].iter().any(|c| group(*c));
    let body = if spaced && body.matches([',', '.']).count() == 1 { body.replace(',', ".") + "\u{1}" } else { body };
    // "10." is a number too, but only at the end.
    let after = letters[end..].iter().collect::<String>();
    let after = if after == "." { String::new() } else { after.trim().to_string() };
    let (mut money, mut after) = (money, after);
    if money.is_empty() && is_money(&after) {
        (money, after) = (after, String::new());
    }
    // A date, a time, a range or a name with a number in it is no figure.
    if after.chars().any(|c| c.is_ascii_digit() || c == '-') && !matches!(after.as_str(), "m2" | "m3" | "km2") || after.chars().count() > 12 || after.split_whitespace().count() > 1 {
        return None;
    }
    let word = after.to_lowercase();
    if !after.is_empty() && !UNITS.contains(&word.as_str()) && !after.contains('/') && !matches!(word.as_str(), "°" | "m2" | "m3" | "km2") {
        return None;
    }
    let r = Read { text: cell.trim().into(), minus: minus || sign == 1, body, money, after };
    r.right().then_some(r)
}

impl Read {
    fn plain(&self) -> &str {
        self.body.trim_end_matches('\u{1}')
    }

    /// Whether the signs can stand where they stand. "1.2.3" and "12,34,5" are no numbers.
    fn right(&self) -> bool {
        let b = self.plain();
        let (dots, commas) = (b.matches('.').count(), b.matches(',').count());
        let groups = |s: &str, by: char| {
            let mut p = s.split(by);
            p.next().is_some_and(|f| (1..=3).contains(&f.len())) && p.all(|g| g.len() == 3)
        };
        match (dots, commas) {
            (0, 0) | (1, 0) | (0, 1) => true,
            (_, 0) => groups(b, '.'),
            (0, _) => groups(b, ','),
            (1, _) if b.find('.') > b.rfind(',') => b.split_once('.').is_some_and(|(a, _)| groups(a, ',')),
            (_, 1) if b.find(',') > b.rfind('.') => b.split_once(',').is_some_and(|(a, _)| groups(a, '.')),
            _ => false,
        }
    }

    /// Which sign stands before the decimals, when the number itself tells.
    fn decimal(&self) -> Option<char> {
        let b = self.plain();
        if self.body.len() != b.len() {
            return Some('.');
        }
        let other = |c: char| if c == ',' { '.' } else { ',' };
        let last = b.rfind([',', '.'])?;
        let sign = b[last..].chars().next()?;
        if b.contains(other(sign)) {
            return Some(sign);
        }
        if b.matches(sign).count() > 1 {
            return Some(other(sign));
        }
        let (whole, part) = (&b[..last], &b[last + 1..]);
        (part.len() != 3 || whole.is_empty() || whole.len() > 3 || whole.starts_with('0')).then_some(sign)
    }

    /// The sign in the middle when it can mean both.
    fn open(&self) -> Option<char> {
        if self.decimal().is_some() { None } else { self.body.chars().find(|c| matches!(c, ',' | '.')) }
    }

    fn value(&self, decimal: char) -> (f64, usize) {
        let d = self.decimal().unwrap_or(decimal);
        let clean: String = self.plain().chars().filter(|c| c.is_ascii_digit() || *c == d).map(|c| if c == d { '.' } else { c }).collect();
        let v: f64 = clean.parse().unwrap_or(0.0);
        (if self.minus && v != 0.0 { -v } else { v }, clean.split_once('.').map_or(0, |(_, p)| p.len()))
    }

    fn unit(&self) -> String {
        format!("{}{}", self.money, self.after)
    }

    fn scale(&self) -> f64 {
        match self.after.to_lowercase().as_str() {
            "k" | "thousand" => 1e3,
            "m" | "million" => 1e6,
            "bn" | "b" | "billion" => 1e9,
            _ => 1.0,
        }
    }
}

#[derive(Default)]
struct Units {
    main: String,
    money: String,
    /// Some figures are short, such as 900K beside 1.2M.
    scaled: bool,
    example: String,
}

fn units_of(list: &[Option<Read>]) -> Units {
    let all: Vec<&Read> = list.iter().flatten().collect();
    let kinds: BTreeSet<&str> = all.iter().map(|r| r.after.as_str()).collect();
    let short = |a: &str| matches!(a, "k" | "K" | "M" | "m" | "bn" | "B" | "million" | "billion" | "thousand");
    // "5 m" beside "5 km" is a length. Only K, M and bn beside each other are short figures.
    let mixed = kinds.len() > 1 && kinds.iter().all(|k| k.is_empty() || short(k)) && kinds.iter().any(|k| short(k)) && (all.iter().any(|r| !r.money.is_empty()) || !kinds.contains("m"));
    let first = |f: &dyn Fn(&Read) -> String| {
        let mut count: Vec<(String, usize)> = vec![];
        for u in all.iter().map(|r| f(r)).filter(|u| !u.is_empty()) {
            match count.iter_mut().find(|c| c.0 == u) {
                Some(c) => c.1 += 1,
                None => count.push((u, 1)),
            }
        }
        let most = count.iter().map(|c| c.1).max().unwrap_or(0);
        count.into_iter().find(|c| c.1 == most).map(|c| c.0).unwrap_or_default()
    };
    let example = all.iter().find(|r| short(&r.after)).map(|r| r.text.clone()).unwrap_or_default();
    Units { main: first(&Read::unit), money: first(&|r| r.money.clone()), scaled: mixed, example }
}

/// Numbers that show by themselves what comma and point mean.
#[derive(Clone, Copy, Default)]
struct Evidence {
    point: usize,
    comma: usize,
}

impl Evidence {
    fn of(cells: &[&str]) -> Evidence {
        let mut e = Evidence::default();
        let read: Vec<Read> = cells.iter().filter_map(|c| read_number(c)).filter(|r| r.body.len() == r.plain().len()).collect();
        for r in &read {
            match r.decimal() {
                Some('.') => e.point += 1,
                Some(_) => e.comma += 1,
                None => {}
            }
        }
        // "12,400", "1,450" and "900": who writes three decimals writes them everywhere, and who leaves out zeros at the
        // end leaves them out in 1,450 too. So the comma makes groups.
        let open: Vec<&Read> = read.iter().filter(|r| r.open().is_some()).collect();
        let mut whole = read.iter().filter(|r| r.body.bytes().all(|b| b.is_ascii_digit())).peekable();
        if e.point + e.comma == 0 && open.iter().any(|r| r.body.ends_with('0')) && whole.peek().is_some() && whole.all(|r| r.body.len() < 4) {
            match open[0].open() {
                Some(',') if open.iter().all(|r| r.open() == Some(',')) => e.point = 1,
                Some('.') if open.iter().all(|r| r.open() == Some('.')) => e.comma = 1,
                _ => {}
            }
        }
        e
    }

    fn with(self, o: &Evidence) -> Evidence {
        Evidence { point: self.point + o.point, comma: self.comma + o.comma }
    }

    /// Only when no number says the opposite.
    fn decimal(&self) -> Option<char> {
        match (self.point, self.comma) {
            (0, 0) => None,
            (_, 0) => Some('.'),
            (0, _) => Some(','),
            _ => None,
        }
    }
}

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

fn month(s: &str) -> Option<u32> {
    let s = s.trim_end_matches('.').to_lowercase();
    if s.len() < 3 || !s.is_ascii() {
        return None;
    }
    MONTHS.iter().position(|m| *m == s || m[..3] == s || s == "sept" && *m == "september").map(|i| i as u32 + 1)
}

/// Days since 1 January 1970.
pub(crate) fn days(y: i64, m: u32, d: u32) -> Option<f64> {
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let long = match m {
        2 => 28 + leap as u32,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if d == 0 || d > long || !(1000..=9999).contains(&y) {
        return None;
    }
    let (y, m) = if m <= 2 { (y - 1, m as i64 + 9) } else { (y, m as i64 - 3) };
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * m + 2) / 5 + d as i64 - 1;
    Some((era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468) as f64)
}

/// The day a cell names. An error for one that can begin with the day or the month.
pub(crate) fn day_of(cell: &str, day_first: Option<bool>) -> Option<Result<f64, ()>> {
    let c = cell.trim();
    // The time of day does not matter in a film.
    let c = c.split_once('T').filter(|(a, b)| a.len() == 10 && b.contains(':')).map_or(c, |x| x.0);
    let c = c.rsplit_once(' ').filter(|(_, b)| b.contains(':') && b.starts_with(|c: char| c.is_ascii_digit())).map_or(c, |x| x.0);
    let num = |s: &str| if (1..=4).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) { s.parse::<u32>().ok() } else { None };
    let year = |s: &str| if s.len() == 4 { num(s).map(i64::from) } else { None };
    let quarter = |s: &str| s.strip_prefix(['Q', 'q']).and_then(num).filter(|q| (1..=4).contains(q));
    for by in ['-', '/', '.'] {
        let p: Vec<&str> = c.split(by).collect();
        match p[..] {
            [y, m, d] if year(y).is_some() => return days(year(y)?, num(m)?, num(d)?).map(Ok),
            [a, b, y] if year(y).is_some() && num(a).is_some() && num(b).is_some() => {
                let (a, b, y) = (num(a)?, num(b)?, year(y)?);
                let first = match day_first {
                    _ if by == '.' || a > 12 => true,
                    _ if b > 12 => false,
                    _ if a == b => true,
                    Some(f) => f,
                    None => return Some(Err(())),
                };
                return if first { days(y, b, a) } else { days(y, a, b) }.map(Ok);
            }
            [a, b] if by != '.' && year(a).is_some() => {
                return if let Some(q) = quarter(b) { days(year(a)?, q * 3 - 2, 1) } else { days(year(a)?, num(b)?, 1) }.map(Ok);
            }
            [a, b] if by != '.' && year(b).is_some() => {
                return if let Some(q) = quarter(a) { days(year(b)?, q * 3 - 2, 1) } else { days(year(b)?, num(a).or_else(|| month(a))?, 1) }.map(Ok);
            }
            _ => {}
        }
    }
    let words: Vec<&str> = c.split([' ', ',']).filter(|w| !w.is_empty()).collect();
    let day = |s: &str| num(s.trim_end_matches(['.']).trim_end_matches("st").trim_end_matches("nd").trim_end_matches("rd").trim_end_matches("th"));
    match words[..] {
        [a, b] if year(b).is_some() => if let Some(q) = quarter(a) { days(year(b)?, q * 3 - 2, 1) } else { days(year(b)?, month(a)?, 1) }.map(Ok),
        [a, b] if year(a).is_some() => if let Some(q) = quarter(b) { days(year(a)?, q * 3 - 2, 1) } else { days(year(a)?, month(b)?, 1) }.map(Ok),
        [d, m, y] if month(m).is_some() => days(year(y)?, month(m)?, day(d)?).map(Ok),
        [m, d, y] if month(m).is_some() => days(year(y)?, month(m)?, day(d)?).map(Ok),
        _ => None,
    }
}

/// The days of a column of dates. None when it holds something else, an error with the example when only a person can tell.
#[allow(clippy::type_complexity)]
fn dates(name: &str, cells: &[&str], day_first: Option<bool>) -> Option<Result<Vec<Option<f64>>, String>> {
    let full = cells.iter().filter(|c| !c.is_empty()).count();
    if full == 0 {
        return None;
    }
    // Years alone are dates when the column says so, or when they climb one after the other.
    let years: Vec<Option<i64>> = cells.iter().map(|c| if c.len() == 4 { c.parse::<i64>().ok().filter(|y| (1500..2200).contains(y)) } else { None }).collect();
    if years.iter().flatten().count() == full {
        let said = ["year", "date", "jahr", "datum", "année", "annee", "fecha", "anno", "ano", "año", "season"].iter().any(|w| name.to_lowercase().split(|c: char| !c.is_alphabetic()).any(|x| x == *w));
        let list: Vec<i64> = years.iter().flatten().copied().collect();
        let climbs = list.len() > 1 && (list.windows(2).all(|w| w[1] - w[0] == list[1] - list[0]) && list[1] != list[0]);
        return (said || climbs).then(|| Ok(years.iter().map(|y| y.and_then(|y| days(y, 1, 1))).collect()));
    }
    // Months without a year, one after the other.
    let named: Vec<u32> = cells.iter().filter_map(|c| month(c)).collect();
    if named.len() == full && full == cells.len() && full > 2 && named.windows(2).all(|w| w[1] == w[0] % 12 + 1) {
        let mut turn = 0;
        let mut last = 0;
        let list = named.iter().map(|m| {
            turn += (*m < last) as i64;
            last = *m;
            days(1970 + turn, *m, 1)
        });
        return Some(Ok(list.collect()));
    }
    // One date that can only be read one way tells about the others.
    let slashes = |first: usize| cells.iter().any(|c| c.split_whitespace().next().and_then(|c| c.split(['/', '-']).nth(first)).is_some_and(|d| d.len() < 4 && d.parse::<u32>().is_ok_and(|d| d > 12)));
    let first = day_first.or(match (slashes(0), slashes(1)) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    });
    let read: Vec<Option<Result<f64, ()>>> = cells.iter().map(|c| day_of(c, first)).collect();
    if read.iter().flatten().count() * 2 <= full {
        return None;
    }
    if let Some(i) = read.iter().position(|r| matches!(r, Some(Err(())))) {
        return Some(Err(cells[i].to_string()));
    }
    Some(Ok(read.into_iter().map(|r| r.and_then(Result::ok)).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Table {
        from_text("t", text, Hints::default()).unwrap_or_else(|e| panic!("{e}: {text}"))
    }

    fn values(t: &Table, name: &str) -> Vec<Option<f64>> {
        let i = t.column(name).unwrap_or_else(|| panic!("no '{name}' in {:?}", t.columns));
        t.rows.iter().map(|r| r.cells[i].value).collect()
    }

    fn sure(t: &Table, name: &str) -> Vec<f64> {
        assert_eq!(t.question, None);
        values(t, name).into_iter().map(|v| v.unwrap_or_else(|| panic!("{:?}", t.doubts))).collect()
    }

    #[test]
    fn twelve_odd_files() {
        // 1. Commas, quotes, a comma in a name, two quotes for one.
        let t = read("Place,Visitors\n\"Bergen, Norway\",\"1,200\"\n\"The \"\"Old\"\" Town\",950.5\nTurku,\"12,400\"\n");
        assert_eq!(sure(&t, "Visitors"), [1200.0, 950.5, 12400.0]);
        assert_eq!((t.rows[0].cells[0].text.as_str(), t.rows[1].cells[0].text.as_str()), ("Bergen, Norway", "The \"Old\" Town"));
        // 2. Semicolons and decimal commas, as Excel writes them in most of Europe.
        let t = read("\u{feff}Monat;Umsatz (€)\r\nJan;1.234,50\r\nFeb;980,25\r\nMar;1.500\r\n");
        assert_eq!(sure(&t, "Umsatz"), [1234.5, 980.25, 1500.0]);
        assert_eq!((t.columns[1].unit.as_str(), t.columns[0].kind), ("€", Kind::Date));
        // 3. Tabs, as they come from a copied sheet, with an empty column at the end.
        let t = read("Team\tShare\t\nRed\t25%\t\nBlue\t75 %\t");
        assert_eq!((t.columns.len(), t.columns[1].kind, sure(&t, "Share")), (2, Kind::Percent, vec![25.0, 75.0]));
        // 4. A line for Excel first.
        assert_eq!(sure(&read("sep=;\nA;B\nx;1,5\ny;2,5"), "B"), [1.5, 2.5]);
        // 5. A heading over the whole sheet, and an empty line under it.
        let t = read("Harbour report 2024,,\n,,\nQuarter,Boats,Cars\nQ1 2024,12,3\nQ2 2024,30,4");
        assert_eq!((t.columns[0].kind, sure(&t, "Boats"), t.rows[0].number), (Kind::Date, vec![12.0, 30.0], 4));
        assert!(t.doubts[0].contains("Harbour report 2024"), "{:?}", t.doubts);
        // 6. No names of columns.
        let t = read("Winter,18\nSpring,34");
        assert_eq!((t.rows.len(), sure(&t, "Column 2")), (2, vec![18.0, 34.0]));
        // 7. Text among the numbers, named with its row.
        let mut rows = String::from("Month,Sales\n");
        (1..=14).for_each(|i| rows += &format!("Week {i},{}\n", if i == 13 { "n/a".into() } else { i.to_string() }));
        let t = read(&rows);
        assert_eq!(t.doubts, ["Row 14, 'Sales': 'n/a' is no number. It is left out."]);
        assert_eq!((values(&t, "Sales")[12], values(&t, "Sales")[13]), (None, Some(14.0)));
        // 8. Money, brackets for losses, a long minus.
        let t = read("Year,Result\n2021,\"$1,200,000\"\n2022,\"($300,000)\"\n2023,\u{2212}$45.50");
        assert_eq!((sure(&t, "Result"), t.columns[1].unit.as_str()), (vec![1_200_000.0, -300_000.0, -45.5], "$"));
        // 9. Groups with spaces and marks.
        let t = read("A;B\nx;1 234,5\ny;12\u{202f}000\nz;1'500");
        assert_eq!(sure(&t, "B"), [1234.5, 12000.0, 1500.0]);
        // 10. Short figures beside each other.
        let t = read("App,Users\nOne,900K\nTwo,1.2M\nThree,2bn");
        assert_eq!(sure(&t, "Users"), [900_000.0, 1_200_000.0, 2_000_000_000.0]);
        assert!(t.doubts[0].contains("900K"), "{:?}", t.doubts);
        // 11. A table from a note, with bars and dashes.
        let t = read("| Fruit | Sold |\n|---|---:|\n| Pear | 4 |\n| Fig | 7 |");
        assert_eq!((sure(&t, "Sold"), t.columns.len()), (vec![4.0, 7.0], 2));
        // 12. Years as names of columns, a line break in a cell, rows of uneven length.
        let t = read("Country,2019,2020\n\"South\nAfrica\",5,6\nChile,7");
        assert_eq!((t.columns[1].name.as_str(), t.rows[0].cells[0].text.as_str(), sure(&t, "2019")), ("2019", "South Africa", vec![5.0, 7.0]));
        assert!(t.doubts.iter().any(|d| d == "Row 3 has 2 cells and not 3. The missing ones are left empty."), "{:?}", t.doubts);
    }

    #[test]
    fn a_comma_that_can_mean_two_things_is_asked_about() {
        assert_eq!(sure(&read("a;b\nx;1,5\ny;1,500"), "b"), [1.5, 1.5]);
        assert_eq!(sure(&read("a\tb\nx\t1.5\ny\t1,500"), "b"), [1.5, 1500.0]);
        assert_eq!(sure(&read("a\tb\nx\t1,500,000\ny\t1,500"), "b"), [1_500_000.0, 1500.0]);
        // Another column of the same file tells.
        assert_eq!(sure(&read("a\tb\tc\nx\t0.5\t1,500\ny\t0.7\t2,500"), "c"), [1500.0, 2500.0]);
        let open = "a,b\nx,\"1,234\"\ny,\"5,678\"";
        let t = read(open);
        let q = t.question.clone().unwrap();
        assert!(q.contains("'1,234' can be 1234 or 1.234") && t.is_unclear(1) && !t.is_unclear(0), "{q}");
        for (sign, v) in [('.', 1234.0), (',', 1.234)] {
            let t = from_text("t", open, Hints { decimal: Some(sign), ..Default::default() }).unwrap();
            assert_eq!(values(&t, "b")[0], Some(v));
        }
        // A small number without decimals beside them tells that the comma makes groups, unless zeros may have been left out.
        assert_eq!(sure(&read("a\tb\nx\t12,400\ny\t900"), "b"), [12400.0, 900.0]);
        assert_eq!(sure(&read("a\tb\nx\t12.400\ny\t900"), "b"), [12400.0, 900.0]);
        assert!(read("a\tb\nx\t1,125\ny\t2").question.is_some());
        // Two numbers that contradict each other decide nothing.
        assert!(read("a\tb\nx\t1,5\ny\t1.5\nz\t1,500").question.is_some());
        assert_eq!(sure(&read("a\tb\nx\t1,5\ny\t1.5"), "b"), [1.5, 1.5]);
    }

    #[test]
    fn dates_are_told_from_numbers() {
        let day = |s: &str| day_of(s, None).and_then(Result::ok);
        assert_eq!((days(1970, 1, 1), days(2000, 3, 1), days(2024, 2, 30)), (Some(0.0), Some(11017.0), None));
        for s in ["2024-03-01", "2024/3/1", "1.3.2024", "Mar 2024", "March 2024", "1 March 2024", "March 1, 2024", "2024-03", "03/2024", "2024-03-01T10:00:00", "2024-03-01 10:00"] {
            assert_eq!(day(s), days(2024, 3, 1), "{s}");
        }
        assert_eq!((day("Q2 2024"), day("2024-Q2"), day("25/12/2024"), day("12/25/2024")), (days(2024, 4, 1), days(2024, 4, 1), days(2024, 12, 25), days(2024, 12, 25)));
        for s in ["12", "3.5", "Winter", "1.2", "May be", "10/20"] {
            assert_eq!(day_of(s, None), None, "{s}");
        }
        let t = read("When,N\n03/04/2024,1\n05/06/2024,2");
        assert!(t.question.unwrap().contains("begin with the day or with the month"));
        let t = read("When,N\n03/04/2024,1\n25/06/2024,2");
        assert_eq!(values(&t, "When")[0], days(2024, 4, 3));
        // Numbers of four digits are years only where that is meant.
        assert_eq!(read("Town,Beds\nA,1890\nB,2010\nC,1700").columns[1].kind, Kind::Number);
        assert_eq!(read("Year,Beds\n1890,3\n2010,4").columns[0].kind, Kind::Date);
        // A winter over the turn of the year keeps its order.
        let t = read("Month,Snow\nNov,1\nDec,2\nJan,3");
        let v = values(&t, "Month");
        assert!(v[0] < v[1] && v[1] < v[2]);
    }

    #[test]
    fn what_is_no_table_is_told() {
        let no = |b: &[u8]| from_bytes("t", b, Hints::default()).unwrap_err();
        assert_eq!(no(b"PK\x03\x04rest"), "Excel files cannot be read yet. In Excel choose Save as, CSV.");
        assert_eq!(no(b"  \n"), "The table is empty.");
        assert!(no(b"a\0b").contains("not a table"));
        assert!(no(b"Name,Value\n").contains("no rows"));
        let t = from_bytes("t", b"Stra\xdfe,Zahl\nK\xf6ln,5\n", Hints::default()).unwrap();
        assert_eq!((t.columns[0].name.as_str(), t.rows[0].cells[0].text.as_str(), t.doubts.len()), ("Straße", "Köln", 1));
        let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain("A\tB\nx\t5".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(sure(&from_bytes("t", &wide, Hints::default()).unwrap(), "B"), [5.0]);
    }

    #[test]
    fn units_come_from_the_name_or_the_cells() {
        let t = read("Car,Speed (km/h),Sales (net),Growth %\nA,120,5,3\nB,140,6,4");
        let c: Vec<(&str, &str)> = t.columns.iter().map(|c| (c.name.as_str(), c.unit.as_str())).collect();
        assert_eq!(c, [("Car", ""), ("Speed", "km/h"), ("Sales (net)", ""), ("Growth", "%")]);
        // One cell in another unit would be a wrong figure.
        let t = read("Box,Weight\nA,5 kg\nB,7 kg\nC,900 g");
        assert_eq!((values(&t, "Weight"), t.columns[1].unit.as_str()), (vec![Some(5.0), Some(7.0), None], "kg"));
        assert!(t.doubts[0].contains("'900 g' is in g and the others in kg"), "{:?}", t.doubts);
        assert_eq!(sure(&read("Winter: 18\nSpring 34"), "Column 2"), [18.0, 34.0]);
    }

    #[test]
    fn any_bytes_are_read_or_refused() {
        let mut seed = 7u64;
        let letters = b"0123456789,.;\t|\"\n\r -()$%aM/:'";
        for _ in 0..4000 {
            let bytes: Vec<u8> = (0..60)
                .map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    letters[(seed >> 33) as usize % letters.len()]
                })
                .collect();
            if let Ok(t) = from_bytes("t", &bytes, Hints::default()) {
                assert!(t.rows.iter().all(|r| r.cells.len() == t.columns.len()));
                assert!(t.rows.iter().flat_map(|r| &r.cells).filter_map(|c| c.value).all(f64::is_finite));
            }
        }
    }
}
