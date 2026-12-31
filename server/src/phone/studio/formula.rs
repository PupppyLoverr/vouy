
use std::collections::{HashMap, HashSet};

const BUDGET: usize = 4_000_000;
const DEPTH: usize = 64;

#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Num(f64),
    Text(String),
    Blank,
    Err(&'static str),
}

pub fn number(s: &str) -> Option<f64> {
    let s = s.trim();
    if !s.bytes().any(|b| b.is_ascii_digit()) || !s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E')) {
        return None;
    }
    s.parse().ok()
}

pub fn show(n: f64) -> String {
    if n == 0. {
        return "0".into();
    }
    if n.abs() >= 1e15 || n.abs() < 1e-9 {
        return format!("{n:e}");
    }
    let s = format!("{n:.10}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn col_name(mut c: usize) -> String {
    let mut out = vec![];
    loop {
        out.push(b'A' + (c % 26) as u8);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    out.iter().rev().map(|b| *b as char).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Ref {
    row: usize,
    col: usize,
}

#[derive(Clone, PartialEq, Debug)]
enum Token {
    Num(f64),
    Str(String),
    Ref(Ref),
    Name(String),
    Op(char),
}

fn read_ref(s: &str) -> Option<(Ref, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    let fixed_col = b.first() == Some(&b'$');
    i += usize::from(fixed_col);
    let (from, mut col) = (i, 0usize);
    while i < b.len() && b[i].is_ascii_alphabetic() && i - from < 4 {
        col = col * 26 + (b[i].to_ascii_uppercase() - b'A') as usize + 1;
        i += 1;
    }
    if i == from || i - from > 3 {
        return None;
    }
    let fixed_row = b.get(i) == Some(&b'$');
    i += usize::from(fixed_row);
    let from = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let row: usize = s[from..i].parse().ok()?;
    if row == 0 || row > 10_000_000 || b.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'(' | b'_')) {
        return None;
    }
    Some((Ref { row: row - 1, col: col - 1 }, i))
}

fn tokens(s: &str) -> Result<Vec<Token>, &'static str> {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let from = i;
        let t = match b[i] {
            c if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'"' => {
                let mut text = String::new();
                i += 1;
                loop {
                    let end = s[i..].find('"').ok_or("#ERROR")? + i;
                    text.push_str(&s[i..end]);
                    i = end + 1;
                    if b.get(i) != Some(&b'"') {
                        break;
                    }
                    text.push('"');
                    i += 1;
                }
                Token::Str(text)
            }
            c if c.is_ascii_digit() || c == b'.' => {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' || (matches!(b[i], b'e' | b'E') && b.get(i + 1).is_some_and(|n| n.is_ascii_digit() || matches!(n, b'-' | b'+')))) {
                    i += if matches!(b[i], b'e' | b'E') { 2 } else { 1 };
                }
                Token::Num(s[from..i].parse().map_err(|_| "#ERROR")?)
            }
            c if c.is_ascii_alphabetic() || c == b'$' => {
                if let Some((r, n)) = read_ref(&s[i..]) {
                    i += n;
                    Token::Ref(r)
                } else {
                    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                        i += 1;
                    }
                    if i == from {
                        return Err("#ERROR");
                    }
                    Token::Name(s[from..i].to_ascii_uppercase())
                }
            }
            b'#' => return Err("#REF!"),
            c @ (b'+' | b'-' | b'*' | b'/' | b'(' | b')' | b',' | b';' | b':') => {
                i += 1;
                Token::Op(c as char)
            }
            _ => return Err("#ERROR"),
        };
        out.push(t);
    }
    Ok(out)
}

#[derive(Clone, Debug)]
enum Expr {
    Num(f64),
    Str(String),
    Cell(usize, usize),
    Range(usize, usize, usize, usize),
    Neg(Box<Expr>),
    Bin(char, Box<Expr>, Box<Expr>),
    Call(Func, Vec<Expr>),
}

#[derive(Clone, Copy, Debug)]
enum Func {
    Sum,
    Average,
    Min,
    Max,
    Count,
}

struct Parser {
    toks: Vec<Token>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn eat(&mut self, c: char) -> bool {
        let hit = self.toks.get(self.at) == Some(&Token::Op(c));
        self.at += usize::from(hit);
        hit
    }

    fn expr(&mut self) -> Result<Expr, &'static str> {
        self.depth += 1;
        if self.depth > DEPTH {
            return Err("#ERROR");
        }
        let mut left = self.term()?;
        loop {
            let op = if self.eat('+') { '+' } else if self.eat('-') { '-' } else { break };
            left = Expr::Bin(op, Box::new(left), Box::new(self.term()?));
        }
        self.depth -= 1;
        Ok(left)
    }

    fn term(&mut self) -> Result<Expr, &'static str> {
        let mut left = self.atom()?;
        loop {
            let op = if self.eat('*') { '*' } else if self.eat('/') { '/' } else { break };
            left = Expr::Bin(op, Box::new(left), Box::new(self.atom()?));
        }
        Ok(left)
    }

    fn atom(&mut self) -> Result<Expr, &'static str> {
        let mut minus = false;
        loop {
            if self.eat('-') {
                minus = !minus;
            } else if !self.eat('+') {
                break;
            }
        }
        let t = self.toks.get(self.at).cloned().ok_or("#ERROR")?;
        self.at += 1;
        let e = match t {
            Token::Num(n) => Expr::Num(n),
            Token::Str(s) => Expr::Str(s),
            Token::Ref(a) => {
                if self.eat(':') {
                    let Some(Token::Ref(b)) = self.toks.get(self.at).cloned() else { return Err("#ERROR") };
                    self.at += 1;
                    Expr::Range(a.row.min(b.row), a.col.min(b.col), a.row.max(b.row), a.col.max(b.col))
                } else {
                    Expr::Cell(a.row, a.col)
                }
            }
            Token::Op('(') => {
                let e = self.expr()?;
                if !self.eat(')') {
                    return Err("#ERROR");
                }
                e
            }
            Token::Name(n) => {
                let f = match n.as_str() {
                    "SUM" => Func::Sum,
                    "AVERAGE" | "AVG" => Func::Average,
                    "MIN" => Func::Min,
                    "MAX" => Func::Max,
                    "COUNT" => Func::Count,
                    _ => return Err("#NAME?"),
                };
                if !self.eat('(') {
                    return Err("#NAME?");
                }
                let mut args = vec![];
                while !self.eat(')') {
                    if !args.is_empty() && !self.eat(',') && !self.eat(';') {
                        return Err("#ERROR");
                    }
                    args.push(self.expr()?);
                }
                Expr::Call(f, args)
            }
            Token::Op(_) => return Err("#ERROR"),
        };
        Ok(if minus { Expr::Neg(Box::new(e)) } else { e })
    }
}

fn parse(src: &str) -> Result<Expr, &'static str> {
    let toks = tokens(src.strip_prefix('=').unwrap_or(src))?;
    let mut p = Parser { toks, at: 0, depth: 0 };
    let e = p.expr()?;
    if p.at == p.toks.len() { Ok(e) } else { Err("#ERROR") }
}

#[derive(Default)]
pub struct Calc {
    done: HashMap<(usize, usize), Value>,
}

pub trait Grid {
    fn rows(&self) -> usize;
    fn cols(&self) -> usize;
    fn text(&self, r: usize, c: usize) -> &str;
}

impl Calc {
    fn plain(&self, g: &dyn Grid, r: usize, c: usize) -> Value {
        let s = g.text(r, c);
        if s.starts_with('=') && s.len() > 1 {
            return self.done.get(&(r, c)).cloned().unwrap_or(Value::Err("#ERROR"));
        }
        match number(s) {
            Some(n) => Value::Num(n),
            None if s.is_empty() => Value::Blank,
            None => Value::Text(s.to_string()),
        }
    }

    pub fn value(&mut self, g: &dyn Grid, r: usize, c: usize) -> Value {
        let is_formula = |r: usize, c: usize| {
            let s = g.text(r, c);
            s.len() > 1 && s.starts_with('=')
        };
        if !is_formula(r, c) || self.done.contains_key(&(r, c)) {
            return self.plain(g, r, c);
        }
        let mut budget = BUDGET;
        let mut open: HashSet<(usize, usize)> = HashSet::new();
        let mut stack: Vec<((usize, usize), Option<Expr>)> = vec![((r, c), None)];
        while let Some((at, expr)) = stack.pop() {
            if self.done.contains_key(&at) {
                continue;
            }
            if let Some(e) = expr {
                let v = match self.eval(g, &e, &mut budget) {
                    Value::Blank => Value::Num(0.),
                    v => v,
                };
                open.remove(&at);
                self.done.insert(at, v);
                continue;
            }
            if !open.insert(at) {
                self.done.insert(at, Value::Err("#CYCLE"));
                continue;
            }
            match parse(g.text(at.0, at.1)) {
                Err(e) => {
                    self.done.insert(at, Value::Err(e));
                }
                Ok(e) => {
                    let mut needs = vec![];
                    let fits = visit(&e, g, &mut budget, &mut |r, c| {
                        if is_formula(r, c) && !self.done.contains_key(&(r, c)) {
                            needs.push((r, c));
                        }
                    });
                    if !fits {
                        self.done.insert(at, Value::Err("#LIMIT"));
                        continue;
                    }
                    if needs.iter().any(|n| open.contains(n)) {
                        self.done.insert(at, Value::Err("#CYCLE"));
                        continue;
                    }
                    stack.push((at, Some(e)));
                    stack.extend(needs.into_iter().map(|n| (n, None)));
                }
            }
        }
        self.plain(g, r, c)
    }

    fn eval(&self, g: &dyn Grid, e: &Expr, budget: &mut usize) -> Value {
        match e {
            Expr::Num(n) => Value::Num(*n),
            Expr::Str(s) => Value::Text(s.clone()),
            Expr::Cell(r, c) => self.plain(g, *r, *c),
            Expr::Range(..) => Value::Err("#VALUE!"),
            Expr::Neg(e) => match as_num(self.eval(g, e, budget)) {
                Ok(n) => Value::Num(-n),
                Err(e) => Value::Err(e),
            },
            Expr::Bin(op, a, b) => {
                let (a, b) = match (as_num(self.eval(g, a, budget)), as_num(self.eval(g, b, budget))) {
                    (Ok(a), Ok(b)) => (a, b),
                    (Err(e), _) | (_, Err(e)) => return Value::Err(e),
                };
                Value::Num(match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    _ if b == 0. => return Value::Err("#DIV/0!"),
                    _ => a / b,
                })
            }
            Expr::Call(f, args) => {
                let (mut n, mut sum, mut lo, mut hi, mut bad) = (0usize, 0., f64::INFINITY, f64::NEG_INFINITY, None);
                let mut take = |x: f64| {
                    n += 1;
                    sum += x;
                    lo = lo.min(x);
                    hi = hi.max(x);
                };
                for a in args {
                    if let Expr::Range(r1, c1, r2, c2) = *a {
                        for r in r1..=r2.min(g.rows().wrapping_sub(1)) {
                            if r >= g.rows() {
                                break;
                            }
                            for c in c1..=c2.min(g.cols()) {
                                match self.plain(g, r, c) {
                                    Value::Num(x) => take(x),
                                    Value::Err(e) => bad = bad.or(Some(e)),
                                    _ => {}
                                }
                            }
                        }
                    } else {
                        match self.eval(g, a, budget) {
                            Value::Num(x) => take(x),
                            Value::Err(e) => bad = bad.or(Some(e)),
                            _ => {}
                        }
                    }
                }
                if let (Some(e), false) = (bad, matches!(f, Func::Count)) {
                    return Value::Err(e);
                }
                Value::Num(match f {
                    Func::Count => n as f64,
                    Func::Sum => sum,
                    Func::Average if n == 0 => return Value::Err("#DIV/0!"),
                    Func::Average => sum / n as f64,
                    Func::Min | Func::Max if n == 0 => 0.,
                    Func::Min => lo,
                    Func::Max => hi,
                })
            }
        }
    }
}

fn as_num(v: Value) -> Result<f64, &'static str> {
    match v {
        Value::Num(n) => Ok(n),
        Value::Blank => Ok(0.),
        Value::Text(_) => Err("#VALUE!"),
        Value::Err(e) => Err(e),
    }
}

fn visit(e: &Expr, g: &dyn Grid, budget: &mut usize, f: &mut dyn FnMut(usize, usize)) -> bool {
    match e {
        Expr::Num(_) | Expr::Str(_) => true,
        Expr::Cell(r, c) => {
            f(*r, *c);
            true
        }
        Expr::Range(r1, c1, r2, c2) => {
            let (r2, c2) = ((r2 + 1).min(g.rows()), (c2 + 1).min(g.cols()));
            let count = r2.saturating_sub(*r1) * c2.saturating_sub(*c1);
            if count > *budget {
                return false;
            }
            *budget -= count;
            for r in *r1..r2 {
                for c in *c1..c2 {
                    f(r, c);
                }
            }
            true
        }
        Expr::Neg(e) => visit(e, g, budget, f),
        Expr::Bin(_, a, b) => visit(a, g, budget, f) && visit(b, g, budget, f),
        Expr::Call(_, args) => args.iter().all(|a| visit(a, g, budget, f)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Cells(Vec<Vec<String>>);
    impl Grid for Cells {
        fn rows(&self) -> usize {
            self.0.len()
        }
        fn cols(&self) -> usize {
            self.0.iter().map(|r| r.len()).max().unwrap_or(0)
        }
        fn text(&self, r: usize, c: usize) -> &str {
            self.0.get(r).and_then(|x| x.get(c)).map_or("", |s| s)
        }
    }
    fn calc(rows: &[&[&str]], r: usize, c: usize) -> Value {
        let g = Cells(rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect());
        Calc::default().value(&g, r, c)
    }

    #[test]
    fn sums_and_mistakes_work_like_the_desktop() {
        let g: &[&[&str]] = &[&["1", "2", "x"], &["3", "", "=A1+B1*2-(A2/3)"], &["=sum(A1:B2; 4)", "=AVERAGE(A1:C1)", "=COUNT(A1:C2)"]];
        assert_eq!(calc(g, 1, 2), Value::Num(4.));
        assert_eq!(calc(g, 2, 0), Value::Num(10.));
        assert_eq!(calc(g, 2, 1), Value::Num(1.5));
        for (f, want) in [("=1/0", "#DIV/0!"), ("=A1", "#CYCLE"), ("=NOPE(1)", "#NAME?"), ("=1+", "#ERROR")] {
            assert_eq!(calc(&[&[f]], 0, 0), Value::Err(want), "{f}");
        }
        assert_eq!([0, 25, 26, 701].map(col_name), ["A", "Z", "AA", "ZZ"]);
        assert_eq!(show(0.1 + 0.2), "0.3");
    }
}
