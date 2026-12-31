use std::path::Path;

use serde_json::{Value, json};

use super::ext;
use super::formula::{Calc, Grid, Value as Cell, col_name, show};

#[path = "sheet_rows.rs"]
mod rows;

const SEND_ROWS: usize = 5_000;
const SEND_COLS: usize = 200;
const MAX_ROWS: usize = 200_000;
const MAX_COLS: usize = 1_024;

struct Row {
    cells: Vec<String>,
    raw: Option<String>,
    eol: &'static str,
}

pub struct Sheet {
    rows: Vec<Row>,
    delim: char,
    eol: &'static str,
    cols: usize,
    rest: String,
}

impl Grid for Sheet {
    fn rows(&self) -> usize {
        self.rows.len()
    }
    fn cols(&self) -> usize {
        self.cols
    }
    fn text(&self, r: usize, c: usize) -> &str {
        self.rows.get(r).and_then(|row| row.cells.get(c)).map_or("", |s| s)
    }
}

fn sniff(text: &str) -> char {
    let (mut counts, mut quoted, mut lines) = ([0usize; 3], false, 0);
    for c in text.chars().take(16_384) {
        match c {
            '"' => quoted = !quoted,
            '\n' if !quoted => {
                lines += 1;
                if lines == 5 {
                    break;
                }
            }
            ',' if !quoted => counts[0] += 1,
            ';' if !quoted => counts[1] += 1,
            '\t' if !quoted => counts[2] += 1,
            _ => {}
        }
    }
    if counts[1] > counts[0] && counts[1] >= counts[2] {
        ';'
    } else if counts[2] > counts[0] {
        '\t'
    } else {
        ','
    }
}

fn delim_for(path: &Path, text: &str) -> char {
    if ext(path) == "tsv" { '\t' } else { sniff(text) }
}

fn encode(cells: &[String], delim: char) -> String {
    let mut out = String::new();
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            out.push(delim);
        }
        if cell.contains([delim, '"', '\n', '\r']) {
            out.push('"');
            out.push_str(&cell.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(cell);
        }
    }
    out
}

pub fn parse(text: &str, delim: char) -> Sheet {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let b = text.as_bytes();
    let d = delim as u8;
    let (mut rows, mut at) = (vec![], 0);
    let mut crlf = None;
    while at < b.len() && rows.len() < MAX_ROWS {
        let start = at;
        let (mut cells, mut cell) = (vec![], String::new());
        let mut quoted = false;
        let mut from = at;
        let end;
        loop {
            if at >= b.len() {
                cell.push_str(&text[from..at]);
                cells.push(std::mem::take(&mut cell));
                end = at;
                break;
            }
            let c = b[at];
            if quoted {
                if c == b'"' {
                    cell.push_str(&text[from..at]);
                    if b.get(at + 1) == Some(&b'"') {
                        cell.push('"');
                        at += 2;
                    } else {
                        quoted = false;
                        at += 1;
                    }
                    from = at;
                } else {
                    at += 1;
                }
                continue;
            }
            match c {
                b'"' if at == from && cell.is_empty() => {
                    quoted = true;
                    at += 1;
                    from = at;
                }
                _ if c == d => {
                    cell.push_str(&text[from..at]);
                    cells.push(std::mem::take(&mut cell));
                    at += 1;
                    from = at;
                }
                b'\n' => {
                    let stop = if at > from && b[at - 1] == b'\r' { at - 1 } else { at };
                    cell.push_str(&text[from..stop]);
                    cells.push(std::mem::take(&mut cell));
                    end = at;
                    break;
                }
                _ => at += 1,
            }
        }
        let line_end = if end > start && b.get(end) == Some(&b'\n') && b[end - 1] == b'\r' { end - 1 } else { end };
        let eol = match b.get(end) {
            Some(b'\n') if line_end < end => "\r\n",
            Some(b'\n') => "\n",
            _ => "",
        };
        if crlf.is_none() && !eol.is_empty() {
            crlf = Some(eol);
        }
        let raw = text[start..line_end].to_string();
        let raw = (encode(&cells, delim) != raw).then_some(raw);
        rows.push(Row { cells, raw, eol });
        at = end + 1;
    }
    let cols = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0).min(MAX_COLS);
    let rest = text.get(at.min(text.len())..).unwrap_or_default().to_string();
    Sheet { rows, delim, eol: crlf.unwrap_or("\n"), cols, rest }
}

impl Sheet {
    fn write(&self) -> String {
        let mut out = String::new();
        let last = self.rows.len().saturating_sub(1);
        for (i, row) in self.rows.iter().enumerate() {
            match &row.raw {
                Some(raw) => out.push_str(raw),
                None => out.push_str(&encode(&row.cells, self.delim)),
            }
            out.push_str(if row.eol.is_empty() && i < last { self.eol } else { row.eol });
        }
        out.push_str(&self.rest);
        out
    }

    fn set(&mut self, r: usize, c: usize, text: &str) {
        while self.rows.len() <= r {
            if let Some(last) = self.rows.last_mut()
                && last.eol.is_empty()
            {
                last.eol = self.eol;
            }
            self.rows.push(Row { cells: vec![], raw: None, eol: self.eol });
        }
        let row = &mut self.rows[r];
        while row.cells.len() <= c {
            row.cells.push(String::new());
        }
        row.cells[c] = text.to_string();
        row.raw = None;
        self.cols = self.cols.max(c + 1);
    }

    fn shown(&self, rows: usize, cols: usize) -> Vec<Vec<String>> {
        let mut calc = Calc::default();
        (0..rows.min(self.rows.len()))
            .map(|r| {
                (0..cols.min(self.rows[r].cells.len()))
                    .map(|c| match calc.value(self, r, c) {
                        Cell::Num(n) => show(n),
                        Cell::Text(s) => s,
                        Cell::Blank => String::new(),
                        Cell::Err(e) => e.to_string(),
                    })
                    .collect()
            })
            .collect()
    }
}

pub fn read(path: &Path, bytes: &[u8]) -> Value {
    let text = String::from_utf8_lossy(bytes);
    let s = parse(&text, delim_for(path, &text));
    let (rows, cols) = (s.rows.len().min(SEND_ROWS), s.cols.min(SEND_COLS));
    let raw: Vec<Vec<&str>> = s.rows.iter().take(rows).map(|r| r.cells.iter().take(cols).map(String::as_str).collect()).collect();
    json!({"rows": s.rows.len(), "cols": s.cols, "text": raw, "shown": s.shown(rows, cols), "cut": rows < s.rows.len() || cols < s.cols})
}

pub fn preview(path: &Path, bytes: &[u8]) -> Value {
    let head = &bytes[..bytes.len().min(64 << 10)];
    let text = String::from_utf8_lossy(head);
    let s = parse(&text, delim_for(path, &text));
    json!({"cells": s.shown(6, 3)})
}

pub fn as_csv(path: &Path, bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let s = parse(&text, delim_for(path, &text));
    s.rows.iter().map(|r| format!("{}\n", encode(&r.cells, ','))).collect()
}

pub fn cell_at(name: &str) -> Option<(usize, usize)> {
    let name = name.trim().to_ascii_uppercase();
    let letters = name.bytes().take_while(u8::is_ascii_alphabetic).count();
    if letters == 0 || letters > 3 {
        return None;
    }
    let col = name[..letters].bytes().fold(0usize, |n, b| n * 26 + (b - b'A') as usize + 1) - 1;
    let row: usize = name[letters..].parse().ok().filter(|r| *r > 0)?;
    (col == 0 || col_name(col).len() == letters).then_some((row - 1, col))
}

fn spot(ask: &Value) -> Result<(usize, usize), String> {
    let (r, c) = match ask["cell"].as_str() {
        Some(name) => cell_at(name).ok_or("That is not a cell name like C9.")?,
        None => (ask["row"].as_u64().ok_or("Say which cell.")? as usize, ask["col"].as_u64().ok_or("Say which cell.")? as usize),
    };
    if r >= MAX_ROWS || c >= MAX_COLS {
        return Err("That cell is too far out.".into());
    }
    Ok((r, c))
}

fn words(ask: &Value) -> Result<&str, String> {
    let value = ask["text"].as_str().ok_or("Say what goes in the cell.")?;
    if value.len() > 32 << 10 {
        return Err("That is too much for one cell.".into());
    }
    Ok(value)
}

fn row_number(v: &Value) -> Result<usize, String> {
    match v.as_u64() {
        Some(n) if n > 0 && (n as usize) <= MAX_ROWS + 1 => Ok(n as usize - 1),
        _ => Err("Rows are counted from 1.".into()),
    }
}

fn column(v: &Value) -> Result<usize, String> {
    match v {
        Value::String(name) => cell_at(&format!("{name}1")).map(|x| x.1).ok_or_else(|| "That is not a column like B.".to_string()),
        _ => v.as_u64().map(|n| n as usize).filter(|n| *n < MAX_COLS).ok_or_else(|| "That is not a column like B.".to_string()),
    }
}

pub fn edit(path: &Path, text: &str, ask: &Value) -> Result<String, String> {
    let mut s = parse(text, delim_for(path, text));
    let mut any = false;
    if !ask["insert_row"].is_null() {
        rows::insert(&mut s, row_number(&ask["insert_row"])?)?;
        any = true;
    }
    if !ask["delete_row"].is_null() {
        let n = match &ask["count"] {
            Value::Null => 1,
            v => v.as_u64().filter(|n| (1..=MAX_ROWS as u64).contains(n)).ok_or("Say how many rows, from 1.")? as usize,
        };
        rows::delete(&mut s, row_number(&ask["delete_row"])?, n)?;
        any = true;
    }
    if let Some(order) = ask.get("sort").filter(|v| !v.is_null()) {
        rows::sort(&mut s, column(&order["col"])?, order["down"].as_bool().unwrap_or(false), order["header"].as_bool().unwrap_or(true))?;
        any = true;
    }
    if let Some(cells) = ask["cells"].as_array().filter(|c| !c.is_empty()) {
        if cells.len() > rows::MOST_CELLS {
            return Err(format!("Change at most {} cells at once.", rows::MOST_CELLS));
        }
        let mut set = Vec::with_capacity(cells.len());
        for one in cells {
            set.push((spot(one)?, words(one)?));
        }
        for ((r, c), value) in set {
            s.set(r, c, value);
        }
        any = true;
    }
    if !ask["cell"].is_null() || !ask["row"].is_null() {
        let (r, c) = spot(ask)?;
        s.set(r, c, words(ask)?);
        any = true;
    }
    if !any {
        return Err("Say which cell.".into());
    }
    let mut out = s.write();
    if text.starts_with('\u{feff}') {
        out.insert(0, '\u{feff}');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUDGET: &str = "Item,Q1,Q2\r\nHosting,420,440\r\n\"Tools, misc\",310,310\r\nTotal,=SUM(B2:B3),=SUM(C2:C3)\r\n";

    #[test]
    fn formulas_are_worked_out_and_text_comes_back_as_it_was() {
        let path = Path::new("budget.csv");
        let v = read(path, BUDGET.as_bytes());
        assert_eq!(v["rows"], 4);
        assert_eq!(v["text"][2][0], "Tools, misc");
        assert_eq!(v["shown"][3][1], "730");
        assert_eq!(v["text"][3][2], "=SUM(C2:C3)");
        assert_eq!(parse(BUDGET, ',').write(), BUDGET);
        let long = "1\n".repeat(MAX_ROWS + 3);
        let grown = edit(Path::new("n.csv"), &long, &json!({"cell": "B1", "text": "2"})).unwrap();
        assert_eq!(grown, format!("1,2\n{}", "1\n".repeat(MAX_ROWS + 2)));
        let odd = "a; b ;\"x\"\"y\"\nlast";
        assert_eq!(parse(odd, ';').write(), odd);
    }

    #[test]
    fn an_edit_changes_one_cell_and_keeps_the_rest_untouched() {
        let path = Path::new("budget.csv");
        let next = edit(path, BUDGET, &json!({"cell": "C2", "text": "500"})).unwrap();
        assert_eq!(next, BUDGET.replace("Hosting,420,440", "Hosting,420,500"));
        assert_eq!(read(path, next.as_bytes())["shown"][3][2], "810");
        let grown = edit(path, "a,b\n", &json!({"cell": "D3", "text": "=1/0"})).unwrap();
        assert_eq!(grown, "a,b\n\n,,,=1/0\n");
        assert_eq!(read(path, grown.as_bytes())["shown"][2][3], "#DIV/0!");
        assert_eq!(edit(path, "a", &json!({"cell": "B1", "text": "x,y"})).unwrap(), "a,\"x,y\"");
        assert!(edit(path, "a", &json!({"cell": "1A", "text": "x"})).is_err());
        assert_eq!(cell_at("aa10"), Some((9, 26)));
    }

    #[test]
    fn rows_are_added_removed_and_sorted_with_their_formulas() {
        let path = Path::new("b.csv");
        let grown = edit(path, BUDGET, &json!({"insert_row": 3, "cells": [{"cell": "A3", "text": "Travel"}, {"cell": "B3", "text": "90"}]})).unwrap();
        assert_eq!(grown, "Item,Q1,Q2\r\nHosting,420,440\r\nTravel,90,\r\n\"Tools, misc\",310,310\r\nTotal,=SUM(B2:B4),=SUM(C2:C4)\r\n");
        let back = edit(path, &grown, &json!({"delete_row": 3})).unwrap();
        assert_eq!(back, BUDGET);
        assert_eq!(edit(path, BUDGET, &json!({"delete_row": 2, "count": 2})).unwrap(), "Item,Q1,Q2\r\nTotal,=SUM(#REF!),=SUM(#REF!)\r\n");
        let sorted = edit(path, &grown, &json!({"sort": {"col": "B"}})).unwrap();
        assert_eq!(sorted, "Item,Q1,Q2\r\nTravel,90,\r\n\"Tools, misc\",310,310\r\nHosting,420,440\r\nTotal,=SUM(B2:B4),=SUM(C2:C4)\r\n");
        let down = edit(path, &grown, &json!({"sort": {"col": 1, "down": true}})).unwrap();
        assert!(down.starts_with("Item,Q1,Q2\r\nHosting,420,440\r\n\"Tools"));
        let own = edit(path, "n,x\n10,=A2*2\n9,b\n,c\nzed,d", &json!({"sort": {"col": "A"}})).unwrap();
        assert_eq!(own, "n,x\n9,b\n10,=A3*2\nzed,d\n,c");
        assert_eq!(edit(path, "a\nb", &json!({"insert_row": 3})).unwrap(), "a\nb\n");
        assert!(edit(path, "a\nb", &json!({"insert_row": 9})).is_err());
        assert!(edit(path, "a", &json!({"delete_row": 1})).is_err());
        assert!(edit(path, "a", &json!({"insert_row": 0})).is_err());
        assert!(edit(path, "a", &json!({})).is_err());
        assert!(edit(path, "a", &json!({"cells": []})).is_err());
        assert!(edit(path, BUDGET, &json!({"delete_row": 2, "count": -3})).is_err());
        assert!(edit(path, BUDGET, &json!({"delete_row": 2, "count": "2"})).is_err());
        let many: Vec<Value> = (0..5001).map(|i| json!({"cell": format!("A{}", i + 1), "text": "x"})).collect();
        assert!(edit(path, "a", &json!({"cells": many})).is_err());
        assert_eq!(rows::shift("=$B$2+\"B2\"+LOG10(B2)", 1, 1), "=$B$3+\"B2\"+LOG10(B3)");
    }

    #[test]
    fn tabs_and_semicolons_are_found() {
        assert_eq!(sniff("a;b;c\n1;2;3\n"), ';');
        assert_eq!(delim_for(Path::new("x.tsv"), "a,b"), '\t');
        assert_eq!(preview(Path::new("x.csv"), b"a,b,c,d\n1,2,3,4\n")["cells"][1], json!(["1", "2", "3"]));
        assert_eq!(as_csv(Path::new("x.tsv"), b"a\tb,c\n"), "a,\"b,c\"\n");
    }
}
