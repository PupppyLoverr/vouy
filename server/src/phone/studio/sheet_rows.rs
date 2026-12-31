use std::cmp::Ordering;

use super::{MAX_ROWS, Row, Sheet};
use super::super::formula::{Calc, Value as Cell, number};

pub const MOST_CELLS: usize = 5_000;

struct Ref {
    start: usize,
    digits: usize,
    end: usize,
    row: usize,
    fixed: bool,
}

fn refs(body: &str) -> Vec<Ref> {
    let b = body.as_bytes();
    let (mut out, mut i, mut quoted) = (vec![], 0, false);
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            quoted = !quoted;
            i += 1;
            continue;
        }
        let edge = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'.');
        if quoted || !edge || !(c == b'$' || c.is_ascii_alphabetic()) {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i + usize::from(c == b'$');
        let letters = j;
        while j < b.len() && b[j].is_ascii_alphabetic() {
            j += 1;
        }
        let ok_letters = (1..=3).contains(&(j - letters));
        let fixed = b.get(j) == Some(&b'$');
        let digits = j + usize::from(fixed);
        let mut k = digits;
        while k < b.len() && b[k].is_ascii_digit() {
            k += 1;
        }
        let after = b.get(k).is_none_or(|n| !(n.is_ascii_alphanumeric() || *n == b'(' || *n == b'_'));
        match body[digits..k].parse::<usize>() {
            Ok(n) if ok_letters && n > 0 && after => {
                out.push(Ref { start, digits, end: k, row: n - 1, fixed });
                i = k;
            }
            _ => i = j.max(i + 1),
        }
    }
    out
}

fn rewrite(src: &str, f: impl Fn(&[Ref], usize) -> (usize, Option<String>)) -> String {
    let Some(body) = src.strip_prefix('=') else { return src.into() };
    let all = refs(body);
    let mut out = String::from("=");
    let (mut from, mut i) = (0, 0);
    while i < all.len() {
        let (used, text) = f(&all, i);
        let last = &all[i + used - 1];
        out.push_str(&body[from..all[i].start]);
        match text {
            Some(t) => out.push_str(&t),
            None => out.push_str(&body[all[i].start..last.end]),
        }
        from = last.end;
        i += used;
    }
    out.push_str(&body[from..]);
    out
}

fn with_row(body: &str, r: &Ref, row: usize) -> String {
    format!("{}{}", &body[r.start..r.digits], row + 1)
}

pub fn shift(src: &str, at: usize, by: isize) -> String {
    let Some(body) = src.strip_prefix('=') else { return src.into() };
    let gone = if by < 0 { at..at + by.unsigned_abs() } else { 0..0 };
    let moved = |v: usize| if v < at { v } else { v.saturating_add_signed(by) };
    rewrite(src, |all, i| {
        let a = &all[i];
        let pair = all.get(i + 1).filter(|b| body[a.end..b.start].trim() == ":");
        match pair {
            Some(b) => {
                let (lo, hi) = (a.row.min(b.row), a.row.max(b.row));
                let (ra, rb) = if a.row <= b.row { (a, b) } else { (b, a) };
                let text = if gone.contains(&lo) && gone.contains(&hi) {
                    "#REF!".to_string()
                } else {
                    let lo = if gone.contains(&lo) { at } else { moved(lo) };
                    let hi = if gone.contains(&hi) { at.saturating_sub(1) } else { moved(hi) };
                    format!("{}:{}", with_row(body, ra, lo), with_row(body, rb, hi))
                };
                (2, Some(text))
            }
            None if gone.contains(&a.row) => (1, Some("#REF!".into())),
            None => (1, Some(with_row(body, a, moved(a.row)))),
        }
    })
}

pub fn move_row(src: &str, from: usize, to: usize) -> String {
    let Some(body) = src.strip_prefix('=') else { return src.into() };
    rewrite(src, |all, i| {
        let a = &all[i];
        (1, (a.row == from && !a.fixed).then(|| with_row(body, a, to)))
    })
}

fn formulas(s: &mut Sheet, f: impl Fn(&str) -> String) {
    for row in &mut s.rows {
        if !row.cells.iter().any(|c| c.starts_with('=')) {
            continue;
        }
        let next: Vec<String> = row.cells.iter().map(|c| if c.starts_with('=') { f(c) } else { c.clone() }).collect();
        if next != row.cells {
            row.cells = next;
            row.raw = None;
        }
    }
}

pub fn insert(s: &mut Sheet, at: usize) -> Result<(), String> {
    if at > s.rows.len() {
        return Err("That row is past the end.".into());
    }
    if s.rows.len() >= MAX_ROWS {
        return Err("This sheet has as many rows as fit.".into());
    }
    formulas(s, |c| shift(c, at, 1));
    let mut eol = s.eol;
    if at == s.rows.len()
        && let Some(last) = s.rows.last_mut()
        && last.eol.is_empty()
    {
        last.eol = s.eol;
        eol = "";
    }
    s.rows.insert(at, Row { cells: vec![String::new(); s.cols], raw: None, eol });
    Ok(())
}

pub fn delete(s: &mut Sheet, at: usize, n: usize) -> Result<(), String> {
    if n == 0 || at + n > s.rows.len() {
        return Err("Those rows are not there.".into());
    }
    if n >= s.rows.len() {
        return Err("A sheet keeps at least one row.".into());
    }
    let tail = s.rows.last().map_or("", |r| r.eol);
    let to_end = at + n == s.rows.len();
    s.rows.drain(at..at + n);
    if to_end && let Some(last) = s.rows.last_mut() {
        last.eol = tail;
    }
    formulas(s, |c| shift(c, at, -(n as isize)));
    Ok(())
}

enum Key {
    Num(f64),
    Text(String),
    Blank,
}

fn key(v: Cell) -> Key {
    match v {
        Cell::Num(n) => Key::Num(n),
        Cell::Blank => Key::Blank,
        Cell::Text(t) if t.trim().is_empty() => Key::Blank,
        Cell::Text(t) => number(&t).map_or_else(|| Key::Text(t.to_lowercase()), Key::Num),
        Cell::Err(e) => Key::Text(e.to_lowercase()),
    }
}

fn compare(a: &Key, b: &Key, down: bool) -> Ordering {
    let o = match (a, b) {
        (Key::Num(a), Key::Num(b)) => a.total_cmp(b),
        (Key::Text(a), Key::Text(b)) => a.cmp(b),
        (Key::Blank, Key::Blank) => return Ordering::Equal,
        (Key::Blank, _) => return Ordering::Greater,
        (_, Key::Blank) => return Ordering::Less,
        (Key::Num(_), _) => Ordering::Less,
        _ => Ordering::Greater,
    };
    if down { o.reverse() } else { o }
}

pub fn fixed_tail(s: &Sheet, from: usize) -> usize {
    let mut tail = s.rows.len();
    while tail > from && s.rows[tail - 1].cells.iter().any(|c| c.starts_with('=')) {
        tail -= 1;
    }
    tail
}

pub fn sort(s: &mut Sheet, col: usize, down: bool, header: bool) -> Result<(), String> {
    if col >= s.cols.max(1) {
        return Err("That column is past the end.".into());
    }
    let from = usize::from(header).min(s.rows.len());
    let tail = fixed_tail(s, from);
    let mut calc = Calc::default();
    let mut keyed: Vec<(Key, usize)> = (from..tail).map(|r| (key(calc.value(s, r, col)), r)).collect();
    keyed.sort_by(|a, b| compare(&a.0, &b.0, down));
    if keyed.iter().enumerate().all(|(i, k)| k.1 == i + from) {
        return Ok(());
    }
    let eols: Vec<&'static str> = s.rows.iter().map(|r| r.eol).collect();
    let mut old: Vec<Option<Row>> = s.rows.drain(from..tail).map(Some).collect();
    let put: Vec<Row> = keyed
        .iter()
        .enumerate()
        .map(|(i, (_, r))| {
            let mut row = old[r - from].take().unwrap_or(Row { cells: vec![], raw: None, eol: "" });
            let to = i + from;
            if *r != to && row.cells.iter().any(|c| c.starts_with('=')) {
                row.cells = row.cells.iter().map(|c| move_row(c, *r, to)).collect();
                row.raw = None;
            }
            row
        })
        .collect();
    s.rows.splice(from..from, put);
    for (row, eol) in s.rows.iter_mut().zip(eols) {
        row.eol = eol;
    }
    Ok(())
}
