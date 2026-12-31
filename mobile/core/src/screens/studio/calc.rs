use std::collections::HashMap;

pub fn col_name(mut c: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (c % 26) as u8);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

pub fn cell_name(row: usize, col: usize) -> String {
    format!("{}{}", col_name(col), row + 1)
}

pub fn parse_cell(name: &str) -> Option<(usize, usize)> {
    let name = name.trim().replace('$', "").to_ascii_uppercase();
    let split = name.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = name.split_at(split);
    if letters.is_empty() || letters.len() > 3 || !letters.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let col = letters.bytes().fold(0usize, |n, b| n * 26 + (b - b'A' + 1) as usize) - 1;
    let row = digits.parse::<usize>().ok()?.checked_sub(1).filter(|r| *r < 1 << 20)?;
    Some((row, col))
}

pub fn number(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', "");
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

pub fn pretty(text: &str) -> String {
    let Some(n) = number(text) else { return text.to_string() };
    if text.contains('e') || text.contains('E') {
        return text.to_string();
    }
    let neg = n < 0.;
    let whole = n.abs().trunc() as u64;
    let frac = text.trim().split_once('.').map(|(_, f)| f.to_string());
    let digits = whole.to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let mut out = if neg { format!("-{grouped}") } else { grouped };
    if let Some(f) = frac.filter(|f| !f.is_empty()) {
        out.push('.');
        out.push_str(&f);
    }
    out
}

pub fn show(n: f64) -> String {
    if (n - n.round()).abs() < 1e-9 && n.abs() < 1e15 {
        format!("{}", n.round() as i64)
    } else {
        let s = format!("{n:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ref(usize, usize),
    Range((usize, usize), (usize, usize)),
    Name(String),
    Op(char),
}

fn lex(src: &str) -> Result<Vec<Tok>, &'static str> {
    let cs: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let s = i;
            while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.') {
                i += 1;
            }
            let t: String = cs[s..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| "#VALUE!")?));
        } else if c.is_ascii_alphabetic() || c == '$' {
            let s = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '$') {
                i += 1;
            }
            let word: String = cs[s..i].iter().collect();
            if i < cs.len() && cs[i] == ':' {
                let s2 = i + 1;
                let mut j = s2;
                while j < cs.len() && (cs[j].is_ascii_alphanumeric() || cs[j] == '$') {
                    j += 1;
                }
                let other: String = cs[s2..j].iter().collect();
                let (a, b) = (parse_cell(&word).ok_or("#REF!")?, parse_cell(&other).ok_or("#REF!")?);
                out.push(Tok::Range(a, b));
                i = j;
            } else if let Some((r, c)) = parse_cell(&word).filter(|_| word.chars().any(|c| c.is_ascii_digit())) {
                out.push(Tok::Ref(r, c));
            } else {
                out.push(Tok::Name(word.to_ascii_uppercase()));
            }
        } else if "+-*/(),".contains(c) {
            out.push(Tok::Op(c));
            i += 1;
        } else {
            return Err("#ERROR");
        }
    }
    Ok(out)
}

pub struct Book<'a> {
    text: &'a [Vec<String>],
    done: HashMap<(usize, usize), Result<f64, &'static str>>,
    busy: Vec<(usize, usize)>,
    deep: usize,
    cut: Option<(usize, usize)>,
}

enum Val {
    One(f64),
    Many(Vec<f64>),
}

impl<'a> Book<'a> {
    pub fn new(text: &'a [Vec<String>]) -> Self {
        Self { text, done: HashMap::new(), busy: Vec::new(), deep: 0, cut: None }
    }

    fn raw(&self, r: usize, c: usize) -> &str {
        self.text.get(r).and_then(|row| row.get(c)).map_or("", String::as_str)
    }

    fn value(&mut self, r: usize, c: usize) -> Result<Option<f64>, &'static str> {
        let raw = self.raw(r, c).to_string();
        if let Some(f) = raw.strip_prefix('=') {
            if let Some(v) = self.done.get(&(r, c)) {
                return v.map(Some);
            }
            if self.busy.contains(&(r, c)) {
                return Err("#CYCLE");
            }
            if self.busy.len() >= 128 {
                self.cut.get_or_insert((r, c));
                return Err("#REF!");
            }
            self.busy.push((r, c));
            let v = self.formula(f);
            self.busy.pop();
            if self.cut.is_none() {
                self.done.insert((r, c), v);
            }
            return v.map(Some);
        }
        Ok(number(&raw))
    }

    fn settle(&mut self, r: usize, c: usize) {
        let mut todo = vec![(r, c)];
        while let Some(&(r, c)) = todo.last() {
            self.cut = None;
            let _ = self.value(r, c);
            match self.cut.take() {
                None => {
                    todo.pop();
                }
                Some(x) if todo.contains(&x) => {
                    self.done.insert(x, Err("#CYCLE"));
                }
                Some(x) if todo.len() >= 4096 => {
                    self.done.insert(x, Err("#REF!"));
                }
                Some(x) => todo.push(x),
            }
        }
    }

    pub fn shown(&mut self, r: usize, c: usize) -> String {
        self.settle(r, c);
        let raw = self.raw(r, c).to_string();
        if raw.starts_with('=') {
            match self.value(r, c) {
                Ok(Some(n)) => show(n),
                Ok(None) => String::new(),
                Err(e) => e.into(),
            }
        } else {
            raw
        }
    }

    fn formula(&mut self, src: &str) -> Result<f64, &'static str> {
        let toks = lex(src)?;
        let mut at = 0;
        let was = std::mem::take(&mut self.deep);
        let v = self.sum(&toks, &mut at);
        self.deep = was;
        let v = v?;
        if at != toks.len() {
            return Err("#ERROR");
        }
        match v {
            Val::One(n) => Ok(n),
            Val::Many(_) => Err("#VALUE!"),
        }
    }

    fn sum(&mut self, t: &[Tok], at: &mut usize) -> Result<Val, &'static str> {
        let mut left = one(self.prod(t, at)?)?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = t.get(*at) {
            *at += 1;
            let right = one(self.prod(t, at)?)?;
            left = if *op == '+' { left + right } else { left - right };
        }
        Ok(Val::One(left))
    }

    fn prod(&mut self, t: &[Tok], at: &mut usize) -> Result<Val, &'static str> {
        let first = self.unit(t, at)?;
        if !matches!(t.get(*at), Some(Tok::Op('*' | '/'))) {
            return Ok(first);
        }
        let mut left = one(first)?;
        while let Some(Tok::Op(op @ ('*' | '/'))) = t.get(*at) {
            *at += 1;
            let right = one(self.unit(t, at)?)?;
            if *op == '/' && right == 0. {
                return Err("#DIV/0!");
            }
            left = if *op == '*' { left * right } else { left / right };
        }
        Ok(Val::One(left))
    }

    fn unit(&mut self, t: &[Tok], at: &mut usize) -> Result<Val, &'static str> {
        if self.deep >= 64 {
            return Err("#ERROR");
        }
        self.deep += 1;
        let v = self.unit_in(t, at);
        self.deep -= 1;
        v
    }

    fn unit_in(&mut self, t: &[Tok], at: &mut usize) -> Result<Val, &'static str> {
        let tok = t.get(*at).cloned().ok_or("#ERROR")?;
        *at += 1;
        match tok {
            Tok::Num(n) => Ok(Val::One(n)),
            Tok::Op('-') => Ok(Val::One(-one(self.unit(t, at)?)?)),
            Tok::Op('+') => self.unit(t, at),
            Tok::Op('(') => {
                let v = self.sum(t, at)?;
                if t.get(*at) != Some(&Tok::Op(')')) {
                    return Err("#ERROR");
                }
                *at += 1;
                Ok(v)
            }
            Tok::Ref(r, c) => Ok(Val::One(self.value(r, c)?.unwrap_or(0.))),
            Tok::Range(a, b) => {
                let mut all = Vec::new();
                let rows = a.0.min(b.0)..=a.0.max(b.0).min(self.text.len().saturating_sub(1));
                for r in rows {
                    let wide = self.text.get(r).map_or(0, Vec::len);
                    for c in a.1.min(b.1)..=a.1.max(b.1).min(wide.saturating_sub(1)) {
                        if let Some(n) = self.value(r, c)? {
                            all.push(n);
                        }
                    }
                }
                Ok(Val::Many(all))
            }
            Tok::Name(name) => {
                if t.get(*at) != Some(&Tok::Op('(')) {
                    return Err("#NAME?");
                }
                *at += 1;
                let mut all = Vec::new();
                while t.get(*at) != Some(&Tok::Op(')')) {
                    match self.sum_or_range(t, at)? {
                        Val::One(n) => all.push(n),
                        Val::Many(m) => all.extend(m),
                    }
                    if t.get(*at) == Some(&Tok::Op(',')) {
                        *at += 1;
                    } else if t.get(*at) != Some(&Tok::Op(')')) {
                        return Err("#ERROR");
                    }
                }
                *at += 1;
                let n = all.len() as f64;
                Ok(Val::One(match name.as_str() {
                    "SUM" => all.iter().sum(),
                    "AVERAGE" if all.is_empty() => return Err("#DIV/0!"),
                    "AVERAGE" => all.iter().sum::<f64>() / n,
                    "MIN" => all.iter().copied().reduce(f64::min).unwrap_or(0.),
                    "MAX" => all.iter().copied().reduce(f64::max).unwrap_or(0.),
                    "COUNT" => n,
                    _ => return Err("#NAME?"),
                }))
            }
            Tok::Op(_) => Err("#ERROR"),
        }
    }

    fn sum_or_range(&mut self, t: &[Tok], at: &mut usize) -> Result<Val, &'static str> {
        if let (Some(Tok::Range(..)), Some(Tok::Op(',' | ')'))) = (t.get(*at), t.get(*at + 1)) {
            return self.unit(t, at);
        }
        self.sum(t, at)
    }
}

fn one(v: Val) -> Result<f64, &'static str> {
    match v {
        Val::One(n) => Ok(n),
        Val::Many(_) => Err("#VALUE!"),
    }
}

pub fn work(text: &[Vec<String>]) -> Vec<Vec<String>> {
    let mut book = Book::new(text);
    (0..text.len()).map(|r| (0..text[r].len()).map(|c| book.shown(r, c)).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn names() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(parse_cell("C9"), Some((8, 2)));
        assert_eq!(parse_cell("$AA$1"), Some((0, 26)));
        assert_eq!(cell_name(8, 2), "C9");
        assert_eq!(parse_cell("9C"), None);
    }

    #[test]
    fn sums_and_errors() {
        let g = grid(&[&["1", "2", "=SUM(A1:B1)"], &["=A1/0", "=C1*2+1", "=A3"], &["=C2", "=FOO(1)", "=AVERAGE(A1:B1, 3)"]]);
        let s = work(&g);
        assert_eq!(s[0][2], "3");
        assert_eq!(s[1][0], "#DIV/0!");
        assert_eq!(s[1][1], "7");
        assert_eq!(s[1][2], "#CYCLE");
        assert_eq!(s[2][1], "#NAME?");
        assert_eq!(s[2][2], "2");
    }

    #[test]
    fn pretty_numbers() {
        assert_eq!(pretty("5080"), "5,080");
        assert_eq!(pretty("1200.5"), "1,200.5");
        assert_eq!(pretty("-1000000"), "-1,000,000");
        assert_eq!(pretty("Q1"), "Q1");
        assert_eq!(pretty("150"), "150");
    }

    #[test]
    fn hostile_sheets_do_not_hang_or_crash() {
        let started = std::time::Instant::now();
        let g = grid(&[&["=SUM(A1:XFD1048576)", "=SUM(A2:ZZZZZZZZZZZZZZZ9)", "=COUNT(B1:B999999999)"]]);
        let s = work(&g);
        assert_eq!(s[0][1], "#REF!");
        assert!(started.elapsed() < std::time::Duration::from_millis(300), "{:?}", started.elapsed());
        let deep = format!("={}1{}", "(".repeat(50_000), ")".repeat(50_000));
        let minus = format!("={}1", "-".repeat(50_000));
        let s = work(&grid(&[&[deep.as_str(), minus.as_str()]]));
        assert_eq!((s[0][0].as_str(), s[0][1].as_str()), ("#ERROR", "#ERROR"));
        let chain: Vec<Vec<String>> = (0..20_000).map(|r| vec![format!("=A{}", r + 2)]).collect();
        let s = std::thread::Builder::new().stack_size(512 << 10).spawn(move || work(&chain)).unwrap().join().unwrap();
        assert_eq!(s[0][0], "0");
        assert_eq!(parse_cell(&"Z".repeat(40)), None);
    }

    #[test]
    fn a_long_running_total_still_adds_up() {
        let n = 3000;
        let up: Vec<Vec<String>> = (0..n).map(|r| vec!["1".to_string(), if r + 1 == n { "=A1".to_string() } else { format!("=B{}+A{}", r + 2, r + 1) }]).collect();
        let s = std::thread::Builder::new().stack_size(512 << 10).spawn(move || work(&up)).unwrap().join().unwrap();
        assert_eq!(s[0][1], n.to_string());
        let ring: Vec<Vec<String>> = (0..300).map(|r| vec![format!("=A{}", (r + 1) % 300 + 1)]).collect();
        let s = work(&ring);
        assert!(s.iter().all(|r| r[0].starts_with('#')), "{:?}", &s[..3]);
    }
}
