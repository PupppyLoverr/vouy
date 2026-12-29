//! A small script language for plugins. It has no way to reach files, processes or the network:
//! all it can do is compute, and call what the [`Host`] offers.

use std::borrow::Cow;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{Map, Number, Value};

pub const MAX_SOURCE: usize = 64 * 1024;
/// How deeply blocks, expressions and lists may be nested. Keeps the stack small.
const MAX_DEPTH: usize = 40;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub time: Duration,
    pub steps: u64,
    /// The largest single value.
    pub value: usize,
    /// All variables together.
    pub held: usize,
    /// All that is made or copied during the run.
    pub made: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { time: Duration::from_secs(5), steps: 5_000_000, value: 4 << 20, held: 16 << 20, made: 128 << 20 }
    }
}

#[derive(Debug, PartialEq, thiserror::Error)]
#[error("Line {line}: {message}")]
pub struct ScriptError {
    pub line: u32,
    pub message: String,
}

/// What the program around the script lets it do.
pub trait Host {
    /// `None` when there is no function of that name.
    fn call(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>>;
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Number(f64),
    Text(String),
    Sign(&'static str),
    End,
}

const SIGNS: [&str; 24] = ["==", "!=", "<=", ">=", "&&", "||", "(", ")", "{", "}", "[", "]", ",", ";", ":", ".", "=", "<", ">", "+", "-", "*", "/", "%"];

fn tokens(source: &str) -> Result<Vec<(Token, u32)>, ScriptError> {
    let mut out = Vec::new();
    let (mut at, mut line) = (0, 1);
    let bytes = source.as_bytes();
    let fail = |line, message: &str| ScriptError { line, message: message.into() };
    while at < bytes.len() {
        let rest = &source[at..];
        let c = rest.chars().next().unwrap_or_default();
        if c == '\n' {
            line += 1;
            at += 1;
        } else if c.is_whitespace() {
            at += c.len_utf8();
        } else if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with('!') && !rest.starts_with("!=") {
            out.push((Token::Sign("!"), line));
            at += 1;
        } else if c.is_ascii_digit() {
            let len = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
            out.push((Token::Number(rest[..len].parse().map_err(|_| fail(line, "This number cannot be read."))?), line));
            at += len;
        } else if c.is_alphabetic() || c == '_' {
            let len = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
            out.push((Token::Name(rest[..len].into()), line));
            at += len;
        } else if c == '"' || c == '\'' {
            let mut text = String::new();
            let mut chars = rest.char_indices().skip(1);
            let end = loop {
                match chars.next() {
                    Some((i, q)) if q == c => break i + 1,
                    Some((_, '\\')) => match chars.next() {
                        Some((_, 'n')) => text.push('\n'),
                        Some((_, 't')) => text.push('\t'),
                        Some((_, other)) => text.push(other),
                        None => return Err(fail(line, "A text has no end.")),
                    },
                    Some((_, '\n')) | None => return Err(fail(line, "A text has no end.")),
                    Some((_, other)) => text.push(other),
                }
            };
            out.push((Token::Text(text), line));
            at += end;
        } else {
            let sign = SIGNS.iter().find(|s| rest.starts_with(**s)).ok_or_else(|| fail(line, &format!("\"{c}\" is not understood.")))?;
            out.push((Token::Sign(sign), line));
            at += sign.len();
        }
    }
    out.push((Token::End, line));
    Ok(out)
}

#[derive(Debug)]
enum Expr {
    Value(Value),
    Var(String),
    List(Vec<Expr>),
    Map(Vec<(String, Expr)>),
    Not(Box<Expr>),
    Minus(Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>, u32),
}

#[derive(Debug)]
enum Statement {
    Let(String, Expr),
    /// A variable, then the keys and indexes into it.
    Assign(String, Vec<Expr>, Expr),
    Run(Expr),
    If(Expr, Vec<Line>, Vec<Line>),
    For(String, Expr, Vec<Line>),
    While(Expr, Vec<Line>),
    Break,
    Continue,
}

#[derive(Debug)]
struct Line(u32, Statement);

/// A checked script.
#[derive(Debug)]
pub struct Program(Vec<Line>);

struct Parser {
    tokens: Vec<(Token, u32)>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.at].0
    }

    fn line(&self) -> u32 {
        self.tokens[self.at].1
    }

    fn fail<T>(&self, message: impl Into<String>) -> Result<T, ScriptError> {
        Err(ScriptError { line: self.line(), message: message.into() })
    }

    fn next(&mut self) -> Token {
        let token = self.tokens[self.at].0.clone();
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        token
    }

    fn take(&mut self, sign: &str) -> bool {
        let found = matches!(self.peek(), Token::Sign(s) if *s == sign);
        if found {
            self.next();
        }
        found
    }

    fn need(&mut self, sign: &str) -> Result<(), ScriptError> {
        if self.take(sign) { Ok(()) } else { self.fail(format!("\"{sign}\" is missing.")) }
    }

    fn name(&mut self) -> Result<String, ScriptError> {
        match self.peek().clone() {
            Token::Name(n) => {
                self.next();
                Ok(n)
            }
            _ => self.fail("A name is missing."),
        }
    }

    fn deeper(&mut self) -> Result<(), ScriptError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { self.fail("This is nested too deeply.") } else { Ok(()) }
    }

    fn block(&mut self) -> Result<Vec<Line>, ScriptError> {
        self.need("{")?;
        self.deeper()?;
        let mut lines = Vec::new();
        while !self.take("}") {
            if *self.peek() == Token::End {
                return self.fail("\"}\" is missing.");
            }
            lines.push(self.statement()?);
        }
        self.depth -= 1;
        Ok(lines)
    }

    fn statement(&mut self) -> Result<Line, ScriptError> {
        let line = self.line();
        let word = match self.peek() {
            Token::Name(n) => n.clone(),
            _ => String::new(),
        };
        let statement = match word.as_str() {
            "let" => {
                self.next();
                let name = self.name()?;
                self.need("=")?;
                let value = self.expr()?;
                self.need(";")?;
                Statement::Let(name, value)
            }
            "if" => {
                self.next();
                let test = self.expr()?;
                let then = self.block()?;
                let mut other = Vec::new();
                if matches!(self.peek(), Token::Name(n) if n == "else") {
                    self.next();
                    if matches!(self.peek(), Token::Name(n) if n == "if") {
                        self.deeper()?;
                        other.push(self.statement()?);
                        self.depth -= 1;
                    } else {
                        other = self.block()?;
                    }
                }
                Statement::If(test, then, other)
            }
            "for" => {
                self.next();
                let name = self.name()?;
                if self.name()? != "in" {
                    return self.fail("\"in\" is missing.");
                }
                let list = self.expr()?;
                Statement::For(name, list, self.block()?)
            }
            "while" => {
                self.next();
                let test = self.expr()?;
                Statement::While(test, self.block()?)
            }
            "break" | "continue" => {
                self.next();
                self.need(";")?;
                if word == "break" { Statement::Break } else { Statement::Continue }
            }
            _ => {
                let start = self.expr()?;
                if self.take("=") {
                    let value = self.expr()?;
                    self.need(";")?;
                    let mut path = Vec::new();
                    let mut at = start;
                    let name = loop {
                        match at {
                            Expr::Var(n) => break n,
                            Expr::Index(of, key) => {
                                path.push(*key);
                                at = *of;
                            }
                            _ => return self.fail("Only a variable or a part of one can be set."),
                        }
                    };
                    path.reverse();
                    Statement::Assign(name, path, value)
                } else {
                    self.need(";")?;
                    Statement::Run(start)
                }
            }
        };
        Ok(Line(line, statement))
    }

    fn expr(&mut self) -> Result<Expr, ScriptError> {
        let depth = self.depth;
        self.deeper()?;
        let out = self.binary(0);
        self.depth = depth;
        out
    }

    fn binary(&mut self, level: usize) -> Result<Expr, ScriptError> {
        const LEVELS: [&[&str]; 6] = [&["||"], &["&&"], &["==", "!="], &["<", "<=", ">", ">="], &["+", "-"], &["*", "/", "%"]];
        let Some(signs) = LEVELS.get(level) else { return self.unary() };
        let mut left = self.binary(level + 1)?;
        loop {
            let Token::Sign(s) = *self.peek() else { return Ok(left) };
            if !signs.contains(&s) {
                return Ok(left);
            }
            self.next();
            // A long chain makes a deep tree too.
            self.deeper()?;
            left = Expr::Binary(s, Box::new(left), Box::new(self.binary(level + 1)?));
        }
    }

    fn unary(&mut self) -> Result<Expr, ScriptError> {
        if self.take("!") {
            self.deeper()?;
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        if self.take("-") {
            self.deeper()?;
            return Ok(Expr::Minus(Box::new(self.unary()?)));
        }
        let mut at = self.primary()?;
        loop {
            if self.take(".") {
                self.deeper()?;
                let key = self.name()?;
                at = Expr::Index(Box::new(at), Box::new(Expr::Value(Value::String(key))));
            } else if self.take("[") {
                self.deeper()?;
                let key = self.expr()?;
                self.need("]")?;
                at = Expr::Index(Box::new(at), Box::new(key));
            } else {
                return Ok(at);
            }
        }
    }

    fn list(&mut self, end: &str) -> Result<Vec<Expr>, ScriptError> {
        let mut out = Vec::new();
        while !self.take(end) {
            out.push(self.expr()?);
            if !self.take(",") {
                self.need(end)?;
                break;
            }
        }
        Ok(out)
    }

    fn primary(&mut self) -> Result<Expr, ScriptError> {
        Ok(match self.next() {
            Token::Number(n) => Expr::Value(number(n)),
            Token::Text(t) => Expr::Value(Value::String(t)),
            Token::Name(n) => match n.as_str() {
                "true" => Expr::Value(Value::Bool(true)),
                "false" => Expr::Value(Value::Bool(false)),
                "null" => Expr::Value(Value::Null),
                _ => {
                    let line = self.line();
                    if self.take("(") { Expr::Call(n, self.list(")")?, line) } else { Expr::Var(n) }
                }
            },
            Token::Sign("(") => {
                let inner = self.expr()?;
                self.need(")")?;
                inner
            }
            Token::Sign("[") => Expr::List(self.list("]")?),
            Token::Sign("{") => {
                let mut fields = Vec::new();
                while !self.take("}") {
                    let key = match self.next() {
                        Token::Name(n) | Token::Text(n) => n,
                        _ => return self.fail("A key is missing."),
                    };
                    self.need(":")?;
                    fields.push((key, self.expr()?));
                    if !self.take(",") {
                        self.need("}")?;
                        break;
                    }
                }
                Expr::Map(fields)
            }
            _ => return self.fail("Something is missing here."),
        })
    }
}

impl Program {
    pub fn parse(source: &str) -> Result<Self, ScriptError> {
        if source.len() > MAX_SOURCE {
            return Err(ScriptError { line: 1, message: "The script is longer than 64 KB.".into() });
        }
        let mut parser = Parser { tokens: tokens(source)?, at: 0, depth: 0 };
        let mut lines = Vec::new();
        while *parser.peek() != Token::End {
            lines.push(parser.statement()?);
        }
        Ok(Self(lines))
    }

    /// Runs the script and returns what it printed.
    pub fn run(&self, host: &mut dyn Host, limits: Limits) -> Result<Vec<String>, ScriptError> {
        let mut run = Run { host, limits, started: Instant::now(), steps: 0, made: 0, held: 0, line: 1, vars: HashMap::new(), printed: Vec::new() };
        match run.block(&self.0) {
            Ok(_) => Ok(run.printed),
            Err(message) => Err(ScriptError { line: run.line, message }),
        }
    }
}

/// Whole numbers stay whole, so that ids and weights are read as such.
pub fn number(n: f64) -> Value {
    if n.fract() == 0. && n.abs() < 9e15 { Value::Number((n as i64).into()) } else { Number::from_f64(n).map_or(Value::Null, Value::Number) }
}

/// The rough size in memory and the nesting of a value.
fn measure(v: &Value) -> (usize, usize) {
    let inner = |parts: &mut dyn Iterator<Item = (usize, &Value)>| {
        parts.fold((32, 1), |(size, depth), (key, v)| {
            let (s, d) = measure(v);
            (size + key + s, depth.max(d + 1))
        })
    };
    match v {
        Value::String(s) => (32 + s.len(), 1),
        Value::Array(l) => inner(&mut l.iter().map(|v| (0, v))),
        Value::Object(m) => inner(&mut m.iter().map(|(k, v)| (32 + k.len(), v))),
        _ => (32, 1),
    }
}

pub fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn truth(v: &Value) -> bool {
    !matches!(v, Value::Null | Value::Bool(false))
}

fn numeric(v: &Value) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| format!("{} is not a number.", short(v)))
}

fn short(v: &Value) -> String {
    let mut s = v.to_string();
    if s.len() > 40 {
        s = s.chars().take(37).collect::<String>() + "...";
    }
    s
}

enum Flow {
    On,
    Break,
    Continue,
}

struct Run<'a> {
    host: &'a mut dyn Host,
    limits: Limits,
    started: Instant,
    steps: u64,
    made: usize,
    held: usize,
    line: u32,
    /// Each with its size.
    vars: HashMap<String, (Value, usize)>,
    printed: Vec<String>,
}

impl Run<'_> {
    fn step(&mut self) -> Result<(), String> {
        self.steps += 1;
        if self.steps > self.limits.steps {
            return Err("The script ran too many steps and was stopped.".into());
        }
        if self.started.elapsed() > self.limits.time {
            return Err(format!("The script ran longer than {} seconds and was stopped.", self.limits.time.as_secs()));
        }
        Ok(())
    }

    /// Counts a new or copied value against the limits.
    fn charge(&mut self, v: &Value) -> Result<usize, String> {
        let (size, depth) = measure(v);
        self.made = self.made.saturating_add(size);
        if size > self.limits.value || depth > MAX_DEPTH || self.made > self.limits.made {
            return Err("The script used too much memory and was stopped.".into());
        }
        Ok(size)
    }

    fn set(&mut self, name: &str, value: Value) -> Result<(), String> {
        let size = self.charge(&value)?;
        let old = self.vars.insert(name.to_string(), (value, size)).map_or(0, |v| v.1);
        self.held = self.held + size - old;
        self.check_held()
    }

    fn check_held(&self) -> Result<(), String> {
        if self.held > self.limits.held { Err("The script used too much memory and was stopped.".into()) } else { Ok(()) }
    }

    fn block(&mut self, lines: &[Line]) -> Result<Flow, String> {
        for Line(line, statement) in lines {
            self.line = *line;
            self.step()?;
            match statement {
                Statement::Let(name, value) => {
                    let value = self.value(value)?;
                    self.set(name, value)?;
                }
                Statement::Assign(name, path, value) => self.assign(name, path, value)?,
                Statement::Run(e) => {
                    self.value(e)?;
                }
                Statement::If(test, then, other) => {
                    let flow = if truth(&self.value(test)?) { self.block(then)? } else { self.block(other)? };
                    if !matches!(flow, Flow::On) {
                        return Ok(flow);
                    }
                }
                Statement::For(name, list, body) => {
                    let list = match self.value(list)? {
                        Value::Array(l) => l,
                        Value::Object(m) => m.keys().map(|k| Value::String(k.clone())).collect(),
                        other => return Err(format!("{} is not a list.", short(&other))),
                    };
                    for item in list {
                        self.step()?;
                        self.set(name, item)?;
                        if matches!(self.block(body)?, Flow::Break) {
                            break;
                        }
                    }
                }
                Statement::While(test, body) => {
                    while truth(&self.value(test)?) {
                        self.step()?;
                        if matches!(self.block(body)?, Flow::Break) {
                            break;
                        }
                    }
                }
                Statement::Break => return Ok(Flow::Break),
                Statement::Continue => return Ok(Flow::Continue),
            }
        }
        Ok(Flow::On)
    }

    fn assign(&mut self, name: &str, path: &[Expr], value: &Expr) -> Result<(), String> {
        let value = self.value(value)?;
        if !self.vars.contains_key(name) {
            return Err(format!("There is no variable \"{name}\". Make it with let."));
        }
        if path.is_empty() {
            return self.set(name, value);
        }
        let keys = path.iter().map(|k| self.value(k)).collect::<Result<Vec<_>, _>>()?;
        let size = self.charge(&value)?;
        let Some((slot, held)) = self.vars.get_mut(name) else { return Ok(()) };
        let mut at = &mut *slot;
        for (i, key) in keys.iter().enumerate() {
            let last = i + 1 == keys.len();
            at = match (at, key) {
                (Value::Array(l), Value::Number(n)) => {
                    let n = n.as_u64().map(|n| n as usize);
                    n.and_then(|n| l.get_mut(n)).ok_or_else(|| format!("The list has no place {}.", short(key)))?
                }
                (Value::Object(m), Value::String(k)) if last || m.contains_key(k) => m.entry(k.clone()).or_insert(Value::Null),
                _ => return Err(format!("There is no part {} to set.", short(key))),
            };
        }
        *at = value;
        // What was there before is still counted. That errs on the safe side.
        *held += size;
        self.held += size;
        let whole = slot.clone();
        if measure(&whole).1 > MAX_DEPTH {
            return Err("The script used too much memory and was stopped.".into());
        }
        self.charge(&whole)?;
        self.check_held()
    }

    fn value(&mut self, e: &Expr) -> Result<Value, String> {
        let v = self.eval(e)?;
        if let Cow::Borrowed(b) = v {
            let owned = b.clone();
            self.charge(&owned)?;
            return Ok(owned);
        }
        Ok(v.into_owned())
    }

    /// A variable that is only looked into is not copied.
    fn peek<'s>(&'s self, e: &Expr) -> Option<&'s Value> {
        match e {
            Expr::Var(name) => self.vars.get(name).map(|v| &v.0),
            _ => None,
        }
    }

    fn eval<'e>(&mut self, e: &'e Expr) -> Result<Cow<'e, Value>, String> {
        self.step()?;
        let made = match e {
            Expr::Value(v) => return Ok(Cow::Borrowed(v)),
            Expr::Var(name) => {
                let v = self.vars.get(name).ok_or_else(|| format!("There is no variable \"{name}\"."))?.0.clone();
                self.charge(&v)?;
                return Ok(Cow::Owned(v));
            }
            Expr::List(items) => {
                let mut out = Vec::new();
                let mut size = 0;
                for item in items {
                    let v = self.value(item)?;
                    size += measure(&v).0;
                    if size > self.limits.value {
                        return Err("The script used too much memory and was stopped.".into());
                    }
                    out.push(v);
                }
                Value::Array(out)
            }
            Expr::Map(fields) => {
                let mut out = Map::new();
                let mut size = 0;
                for (key, item) in fields {
                    let v = self.value(item)?;
                    size += measure(&v).0;
                    if size > self.limits.value {
                        return Err("The script used too much memory and was stopped.".into());
                    }
                    out.insert(key.clone(), v);
                }
                Value::Object(out)
            }
            Expr::Not(a) => Value::Bool(!truth(&*self.eval(a)?)),
            Expr::Minus(a) => number(-numeric(&*self.eval(a)?)?),
            Expr::Binary(sign, a, b) => self.binary(sign, a, b)?,
            Expr::Index(of, key) => {
                let key = self.value(key)?;
                let part = |from: &Value| match (from, &key) {
                    (Value::Array(l), Value::Number(n)) => n.as_u64().and_then(|n| l.get(n as usize)).cloned(),
                    (Value::Object(m), Value::String(k)) => Some(m.get(k).cloned().unwrap_or(Value::Null)),
                    _ => None,
                };
                let found = match self.peek(of) {
                    Some(v) => part(v),
                    None => part(&*self.eval(of)?),
                };
                found.ok_or_else(|| format!("There is nothing at {}.", short(&key)))?
            }
            Expr::Call(name, args, line) => {
                self.line = *line;
                self.call(name, args)?
            }
        };
        self.charge(&made)?;
        Ok(Cow::Owned(made))
    }

    fn binary(&mut self, sign: &str, a: &Expr, b: &Expr) -> Result<Value, String> {
        let a = self.value(a)?;
        if sign == "&&" || sign == "||" {
            let done = truth(&a) == (sign == "||");
            return Ok(Value::Bool(if done { truth(&a) } else { truth(&*self.eval(b)?) }));
        }
        let b = self.value(b)?;
        Ok(match sign {
            "==" => Value::Bool(same(&a, &b)),
            "!=" => Value::Bool(!same(&a, &b)),
            "+" if a.is_string() || b.is_string() => Value::String(text_of(&a) + &text_of(&b)),
            "+" if a.is_array() && b.is_array() => {
                let mut l = a.as_array().cloned().unwrap_or_default();
                l.extend(b.as_array().cloned().unwrap_or_default());
                Value::Array(l)
            }
            "<" | "<=" | ">" | ">=" => {
                let order = match (&a, &b) {
                    (Value::String(a), Value::String(b)) => a.cmp(b),
                    _ => numeric(&a)?.total_cmp(&numeric(&b)?),
                };
                Value::Bool(match sign {
                    "<" => order.is_lt(),
                    "<=" => order.is_le(),
                    ">" => order.is_gt(),
                    _ => order.is_ge(),
                })
            }
            _ => {
                let (a, b) = (numeric(&a)?, numeric(&b)?);
                if b == 0. && matches!(sign, "/" | "%") {
                    return Err("Division by zero.".into());
                }
                number(match sign {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" => a / b,
                    _ => a % b,
                })
            }
        })
    }

    fn call(&mut self, name: &str, args: &[Expr]) -> Result<Value, String> {
        if args.len() > 8 {
            return Err(format!("\"{name}\" takes at most 8 values."));
        }
        if name == "push" {
            let [Expr::Var(list), item] = args else { return Err("push takes a list variable and a value.".into()) };
            let item = self.value(item)?;
            let size = self.charge(&item)?;
            let deep = measure(&item).1 + 1 > MAX_DEPTH;
            let limit = self.limits.value;
            let Some((Value::Array(l), held)) = self.vars.get_mut(list) else { return Err(format!("\"{list}\" is not a list.")) };
            if deep || *held + size > limit {
                return Err("The script used too much memory and was stopped.".into());
            }
            l.push(item);
            *held += size;
            self.held += size;
            self.check_held()?;
            return Ok(Value::Null);
        }
        let values = args.iter().map(|a| self.value(a)).collect::<Result<Vec<_>, _>>()?;
        if let Some(found) = self.builtin(name, &values) {
            return found;
        }
        self.host.call(name, &values).unwrap_or_else(|| Err(format!("There is no function \"{name}\".")))
    }

    fn builtin(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>> {
        const NAMES: [&str; 17] =
            ["print", "len", "range", "round", "floor", "ceil", "abs", "min", "max", "str", "num", "contains", "split", "join", "upper", "lower", "trim"];
        if !NAMES.contains(&name) {
            return None;
        }
        let limit = self.limits.value;
        Some((|| {
            let first = args.first().ok_or_else(|| format!("\"{name}\" needs a value."))?;
            let second = args.get(1);
            let second_text = || second.map(text_of).ok_or_else(|| format!("\"{name}\" needs two values."));
            Ok(match name {
                "print" => {
                    if self.printed.len() < 100 {
                        let line = args.iter().map(text_of).collect::<Vec<_>>().join(" ");
                        self.printed.push(line.chars().take(500).collect());
                    }
                    Value::Null
                }
                "len" => number(match first {
                    Value::String(s) => s.chars().count(),
                    Value::Array(l) => l.len(),
                    Value::Object(m) => m.len(),
                    _ => return Err("len takes a text, list or map.".into()),
                } as f64),
                "range" => {
                    let (from, to) = match second {
                        Some(to) => (numeric(first)?, numeric(to)?),
                        None => (0., numeric(first)?),
                    };
                    if to - from > 100_000. {
                        return Err("range makes at most 100000 numbers.".into());
                    }
                    Value::Array((from as i64..to as i64).map(|i| Value::Number(i.into())).collect())
                }
                "round" => number(numeric(first)?.round()),
                "floor" => number(numeric(first)?.floor()),
                "ceil" => number(numeric(first)?.ceil()),
                "abs" => number(numeric(first)?.abs()),
                "min" | "max" => {
                    let (a, b) = (numeric(first)?, numeric(second.ok_or("Two numbers are needed.")?)?);
                    number(if name == "min" { a.min(b) } else { a.max(b) })
                }
                "str" => Value::String(text_of(first)),
                "num" => text_of(first).trim().parse().map(number).unwrap_or(Value::Null),
                "contains" => Value::Bool(match first {
                    Value::Array(l) => l.iter().any(|v| second.is_some_and(|s| same(v, s))),
                    other => text_of(other).contains(&second_text()?),
                }),
                "split" => {
                    let by = second_text()?;
                    let text = text_of(first);
                    let parts: Vec<Value> = if by.is_empty() {
                        text.chars().take(100_000).map(|c| c.to_string().into()).collect()
                    } else {
                        text.split(&by).take(100_000).map(Value::from).collect()
                    };
                    Value::Array(parts)
                }
                "join" => {
                    let by = second_text()?;
                    let parts: Vec<String> = first.as_array().ok_or("join takes a list.")?.iter().map(text_of).collect();
                    if parts.iter().map(|p| p.len() + by.len()).sum::<usize>() > limit {
                        return Err("The script used too much memory and was stopped.".into());
                    }
                    Value::String(parts.join(&by))
                }
                "upper" => Value::String(text_of(first).to_uppercase()),
                "lower" => Value::String(text_of(first).to_lowercase()),
                _ => Value::String(text_of(first).trim().into()),
            })
        })())
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct None_;
    impl Host for None_ {
        fn call(&mut self, _: &str, _: &[Value]) -> Option<Result<Value, String>> {
            None
        }
    }

    fn run(source: &str) -> Result<Vec<String>, ScriptError> {
        Program::parse(source)?.run(&mut None_, Limits::default())
    }

    #[test]
    fn scripts_compute() {
        let out = run("let a = []; for i in range(5) { if i == 2 { continue; } push(a, i * 2); }\n\
             let m = {name: 'x', list: a}; m.list[0] = 9; print(m.list, len(a), m.name + 1);\n\
             let n = 0; while true { n = n + 1; if n >= 3 { break; } } print(n, -n % 2, !false && 1 < 2);")
        .unwrap();
        assert_eq!(out, ["[9,2,6,8] 4 x1", "3 -1 true"]);
    }

    #[test]
    fn errors_name_the_line() {
        assert_eq!(run("let a = 1;\nnope();").unwrap_err().to_string(), "Line 2: There is no function \"nope\".");
        assert_eq!(run("let a = 1\n").unwrap_err().line, 2);
        for bad in ["x = 1;", "print(1/0);", "print(\"a);", "break", "@"] {
            assert!(run(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn runaway_scripts_stop() {
        let limits = Limits { time: Duration::from_millis(200), ..Default::default() };
        let stop = |s: &str| Program::parse(s).unwrap().run(&mut None_, limits).unwrap_err().message;
        assert!(stop("while true {}").contains("stopped"));
        for hungry in [
            "let s = 'aaaaaaaaaaaaaaaa'; while true { s = s + s; }",
            "let a = []; while true { a = [a, a]; }",
            "let a = []; while true { a = [a]; }",
            "let a = [0]; while true { a[0] = a; }",
            "let m = {}; while true { m.x = m; }",
            "let a = []; while true { push(a, 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'); }",
        ] {
            assert!(stop(hungry).contains("stopped"), "{hungry}");
        }
    }

    #[test]
    fn deep_source_does_not_overflow() {
        for bad in ["(".repeat(20_000), format!("let a = {}1;", "1+".repeat(20_000)), "-".repeat(20_000), format!("let a = x{};", "[0]".repeat(10_000))] {
            assert!(Program::parse(&bad).is_err());
        }
        assert!(Program::parse(&"if true {".repeat(5_000)).is_err());
        assert!(Program::parse(&format!("if a {{}} {}", "else if a {} ".repeat(4_000))).is_err());
    }
}
