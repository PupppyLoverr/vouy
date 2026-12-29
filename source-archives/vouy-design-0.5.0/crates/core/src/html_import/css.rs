//! Style sheets: rules, selectors, media queries and the cascade.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use super::dom::{Dom, Element};
use super::values::{self, Ctx, split};
use super::{MAX_RULES, Report};

pub type Vars = Rc<BTreeMap<Rc<str>, Rc<str>>>;

#[derive(Clone, Debug)]
pub struct Decl {
    pub name: Rc<str>,
    pub value: Rc<str>,
    pub important: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Itself,
    Before,
    After,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Link {
    Inside,
    Child,
    Next,
    Later,
}

#[derive(Clone, Debug)]
enum Test {
    Tag(String),
    Id(String),
    Class(String),
    Attr(String, char, String),
    Root,
    First,
    Last,
    Only,
    FirstOfType,
    LastOfType,
    Empty,
    Nth { a: i32, b: i32, last: bool, of_type: bool },
    Not(Vec<Vec<Test>>),
    Is(Vec<Vec<Test>>),
}

#[derive(Clone, Debug)]
struct Selector {
    /// From the element outwards, each with how it hangs on the one before.
    steps: Vec<(Link, Vec<Test>)>,
    part: Part,
    weight: (u32, u32, u32),
}

struct Rule {
    selector: Selector,
    decls: Rc<Vec<Decl>>,
    layer: usize,
    order: usize,
}

/// What a query may ask for.
#[derive(Clone, Copy)]
pub struct Screen {
    pub width: f32,
    pub height: f32,
}

pub struct Sheet {
    rules: Vec<Rule>,
    by_id: HashMap<String, Vec<usize>>,
    by_class: HashMap<String, Vec<usize>>,
    by_tag: HashMap<String, Vec<usize>>,
    others: Vec<usize>,
    layers: Vec<String>,
    screen: Screen,
    /// Steps left for comparing selectors, so that no file can take forever.
    left: Cell<u64>,
}

/// The layer of the rules that do not come from the page.
const BROWSER: &str = "browser";
const UNLAYERED: usize = usize::MAX;
const MAX_BLOCKS: usize = 16;
const MAX_STEPS: usize = 12;
const MAX_VALUE: usize = 64 * 1024;
/// Brackets can be nested, and each level is a call.
const MAX_SELECTOR: usize = 4096;

impl Sheet {
    pub fn new(screen: Screen) -> Self {
        Self {
            rules: Vec::new(),
            by_id: HashMap::new(),
            by_class: HashMap::new(),
            by_tag: HashMap::new(),
            others: Vec::new(),
            layers: Vec::new(),
            screen,
            left: Cell::new(60_000_000),
        }
    }

    pub fn read(&mut self, text: &str, report: &mut Report) {
        let text = without_comments(text);
        self.block(&text, None, UNLAYERED, 0, report);
    }

    /// Whether the steps ran out, so that some rules were not compared.
    pub fn tired(&self) -> bool {
        self.left.get() == 0
    }

    pub fn knows_class(&self, class: &str) -> bool {
        self.by_class.contains_key(class)
    }

    fn layer(&mut self, outer: usize, name: &str) -> usize {
        let name = match self.layers.get(outer) {
            Some(o) => format!("{o}.{name}"),
            None => name.to_string(),
        };
        self.layers.iter().position(|l| *l == name && !name.is_empty()).unwrap_or_else(|| {
            self.layers.push(name);
            self.layers.len() - 1
        })
    }

    fn block(&mut self, text: &str, outer: Option<&str>, layer: usize, depth: usize, report: &mut Report) {
        if depth > MAX_BLOCKS {
            return;
        }
        let mut own = String::new();
        for part in parts(text) {
            match part {
                Piece::Line(line) => {
                    if let Some(names) = line.strip_prefix("@layer") {
                        for name in names.split(',') {
                            self.layer(layer, name.trim());
                        }
                    } else if !line.starts_with('@') && outer.is_some() {
                        own.push_str(line);
                        own.push(';');
                    }
                }
                Piece::Block(head, body) => {
                    let Some(at) = head.strip_prefix('@') else {
                        let list = match outer {
                            Some(outer) => nest(outer, head),
                            None => head.to_string(),
                        };
                        let cost = list.len() as u64;
                        if self.left.get() < cost {
                            report.rules += 1;
                            return;
                        }
                        self.left.set(self.left.get() - cost);
                        self.block(body, Some(&list), layer, depth + 1, report);
                        continue;
                    };
                    let (name, query) = at.split_at(at.find(|c: char| c.is_whitespace() || c == '(').unwrap_or(at.len()));
                    match name {
                        "media" if media(query, self.screen) => self.block(body, outer, layer, depth + 1, report),
                        "supports" if !query.trim_start().starts_with("not") => self.block(body, outer, layer, depth + 1, report),
                        "layer" => {
                            let layer = self.layer(layer, query.trim());
                            self.block(body, outer, layer, depth + 1, report);
                        }
                        "container" => report.containers += 1,
                        "scope" => report.selectors += 1,
                        n if n.ends_with("keyframes") => report.animations += 1,
                        _ => {}
                    }
                }
            }
        }
        if let Some(outer) = outer {
            let decls = Rc::new(declarations(&own));
            if !decls.is_empty() {
                self.rule(outer, decls, layer, report);
            }
        }
    }

    fn rule(&mut self, list: &str, decls: Rc<Vec<Decl>>, layer: usize, report: &mut Report) {
        for text in split(list, ',') {
            if self.rules.len() >= MAX_RULES {
                report.rules += 1;
                return;
            }
            let selector = match selector(text) {
                Ok(s) => s,
                Err(Skip::State) => continue,
                Err(Skip::Unknown) => {
                    report.selectors += 1;
                    continue;
                }
            };
            let at = self.rules.len();
            let own = &selector.steps[0].1;
            let id = own.iter().find_map(|t| if let Test::Id(i) = t { Some(i.clone()) } else { None });
            let class = own.iter().find_map(|t| if let Test::Class(i) = t { Some(i.clone()) } else { None });
            let tag = own.iter().find_map(|t| if let Test::Tag(i) = t { Some(i.clone()) } else { None });
            match (id, class, tag) {
                (Some(i), _, _) => self.by_id.entry(i).or_default().push(at),
                (_, Some(c), _) => self.by_class.entry(c).or_default().push(at),
                (_, _, Some(t)) => self.by_tag.entry(t).or_default().push(at),
                _ => self.others.push(at),
            }
            self.rules.push(Rule { selector, decls: decls.clone(), layer, order: at });
        }
    }

    /// The declarations for an element, the weakest first: those of the browser, and those of the page.
    pub fn matching(&self, dom: &Dom, e: usize, part: Part) -> (Vec<Decl>, Vec<Decl>) {
        let el = &dom.all[e];
        let mut found: Vec<&Rule> = Vec::new();
        let lists = [self.by_id.get(&el.id), self.by_tag.get(&el.tag), Some(&self.others)];
        let mut classes: Vec<&String> = el.classes.iter().collect();
        classes.sort();
        classes.dedup();
        for i in lists.into_iter().flatten().chain(classes.iter().filter_map(|c| self.by_class.get(*c))).flatten() {
            let rule = &self.rules[*i];
            if rule.selector.part == part && self.fits(dom, e, &rule.selector.steps) {
                found.push(rule);
            }
        }
        found.sort_by_key(|r| (r.layer, r.selector.weight, r.order));
        let (browser, page): (Vec<&Rule>, Vec<&Rule>) = found.into_iter().partition(|r| self.layers.get(r.layer).is_some_and(|l| l == BROWSER));
        let of = |important: bool| page.iter().flat_map(|r| r.decls.iter()).filter(move |d| d.important == important).cloned();
        (browser.iter().flat_map(|r| r.decls.iter()).cloned().collect(), of(false).chain(of(true)).collect())
    }

    fn fits(&self, dom: &Dom, e: usize, steps: &[(Link, Vec<Test>)]) -> bool {
        let left = self.left.get();
        if left == 0 {
            return false;
        }
        self.left.set(left - 1);
        let Some(((_, tests), further)) = steps.split_first() else { return true };
        let el = &dom.all[e];
        // Some tests go through all the neighbours.
        let further_link = further.first().map(|(l, _)| *l);
        if tests.iter().any(counts) || matches!(further_link, Some(Link::Next | Link::Later)) {
            let near = el.parent.map_or(1, |p| dom.all[p].children.len()) as u64;
            self.left.set(self.left.get().saturating_sub(near / 2));
        }
        if !tests.iter().all(|t| holds(dom, e, t)) {
            return false;
        }
        let Some(link) = further_link else { return true };
        match link {
            Link::Child => el.parent.is_some_and(|p| self.fits(dom, p, further)),
            Link::Inside => {
                let mut up = el.parent;
                while let Some(p) = up {
                    if self.fits(dom, p, further) {
                        return true;
                    }
                    up = dom.all[p].parent;
                }
                false
            }
            Link::Next | Link::Later => {
                let Some(p) = el.parent else { return false };
                let mut before = dom.all[p].elements().take_while(|s| *s != e);
                match link {
                    Link::Next => before.last().is_some_and(|s| self.fits(dom, s, further)),
                    _ => before.any(|s| self.fits(dom, s, further)),
                }
            }
        }
    }
}

fn counts(test: &Test) -> bool {
    match test {
        Test::Last | Test::Only | Test::LastOfType | Test::Nth { last: true, .. } => true,
        Test::Not(list) | Test::Is(list) => list.iter().flatten().any(counts),
        _ => false,
    }
}

fn holds(dom: &Dom, e: usize, test: &Test) -> bool {
    let el = &dom.all[e];
    let siblings = |of_type: bool| match el.parent {
        Some(p) => dom.all[p].elements().filter(|s| !of_type || dom.all[*s].tag == el.tag).count(),
        None => 1,
    };
    match test {
        Test::Tag(t) => el.tag == *t,
        Test::Id(i) => el.id == *i,
        Test::Class(c) => el.classes.iter().any(|x| x == c),
        Test::Attr(name, op, want) => attribute(el, name, *op, want),
        Test::Root => el.parent.is_none(),
        Test::First => el.index == 0,
        Test::Last => el.index + 1 == siblings(false),
        Test::Only => siblings(false) == 1,
        Test::FirstOfType => el.index_of_type == 0,
        Test::LastOfType => el.index_of_type + 1 == siblings(true),
        Test::Empty => el.children.is_empty(),
        Test::Nth { a, b, last, of_type } => {
            let at = if *of_type { el.index_of_type } else { el.index };
            let at = if *last { siblings(*of_type).saturating_sub(at) } else { at + 1 } as i32;
            let off = at - b;
            if *a == 0 { off == 0 } else { off % a == 0 && off / a >= 0 }
        }
        Test::Not(list) => !list.iter().any(|c| c.iter().all(|t| holds(dom, e, t))),
        Test::Is(list) => list.iter().any(|c| c.iter().all(|t| holds(dom, e, t))),
    }
}

fn attribute(el: &Element, name: &str, op: char, want: &str) -> bool {
    let Some(v) = el.attr(name) else { return false };
    match op {
        ' ' => true,
        '=' => v == want,
        '^' => !want.is_empty() && v.starts_with(want),
        '$' => !want.is_empty() && v.ends_with(want),
        '*' => !want.is_empty() && v.contains(want),
        '~' => v.split_ascii_whitespace().any(|w| w == want),
        _ => v == want || v.strip_prefix(want).is_some_and(|r| r.starts_with('-')),
    }
}

fn nest(outer: &str, inner: &str) -> String {
    let mut out = Vec::new();
    let mut size = 0;
    for o in split(outer, ',') {
        for i in split(inner, ',') {
            let one = if i.contains('&') { i.replace('&', o) } else { format!("{o} {i}") };
            size += one.len();
            if size > MAX_VALUE {
                return out.join(",");
            }
            out.push(one);
        }
    }
    out.join(",")
}

enum Skip {
    /// Only while the pointer or the keyboard is on the element, so never here.
    State,
    Unknown,
}

/// The name at the start, with `\` before signs that do not belong to names.
fn name(text: &str) -> (String, &str) {
    let mut out = String::new();
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            let rest = &text[i + 1..];
            let hex = rest.bytes().take(6).take_while(u8::is_ascii_hexdigit).count();
            if hex > 0 {
                out.extend(u32::from_str_radix(&rest[..hex], 16).ok().and_then(char::from_u32));
                chars.by_ref().take(hex).for_each(drop);
                if text[i + 1 + hex..].starts_with(' ') {
                    chars.next();
                }
            } else {
                out.extend(chars.next().map(|(_, c)| c));
            }
        } else if c.is_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii() {
            out.push(c);
        } else {
            return (out, &text[i..]);
        }
    }
    (out, "")
}

fn selector(text: &str) -> Result<Selector, Skip> {
    if text.len() > MAX_SELECTOR {
        return Err(Skip::Unknown);
    }
    let mut steps: Vec<(Link, Vec<Test>)> = Vec::new();
    let mut part = Part::Itself;
    let mut weight = (0, 0, 0);
    let mut rest = text.trim();
    let mut link = Link::Inside;
    while !rest.is_empty() {
        if part != Part::Itself || steps.len() >= MAX_STEPS {
            return Err(Skip::Unknown);
        }
        let (tests, after) = compound(rest, &mut part, &mut weight)?;
        // The link belongs to the pair, and is kept with the outer one when read from the right.
        steps.push((link, tests));
        rest = after.trim_start();
        link = match rest.chars().next() {
            Some('>') => Link::Child,
            Some('+') => Link::Next,
            Some('~') => Link::Later,
            _ => Link::Inside,
        };
        if link != Link::Inside {
            rest = rest[1..].trim_start();
            if rest.is_empty() {
                return Err(Skip::Unknown);
            }
        }
    }
    if steps.is_empty() {
        return Err(Skip::Unknown);
    }
    let links: Vec<Link> = steps.iter().map(|(l, _)| *l).collect();
    let count = steps.len();
    let steps =
        steps.into_iter().enumerate().rev().map(|(i, (_, t))| (links.get(i + 1).copied().filter(|_| i + 1 < count).unwrap_or(Link::Inside), t)).collect();
    Ok(Selector { steps, part, weight })
}

fn compound<'a>(text: &'a str, part: &mut Part, weight: &mut (u32, u32, u32)) -> Result<(Vec<Test>, &'a str), Skip> {
    let mut tests = Vec::new();
    let mut rest = text;
    let mut any = false;
    while let Some(c) = rest.chars().next() {
        match c {
            '*' => rest = &rest[1..],
            '#' => {
                let (n, after) = name(&rest[1..]);
                tests.push(Test::Id(n));
                weight.0 += 1;
                rest = after;
            }
            '.' => {
                let (n, after) = name(&rest[1..]);
                tests.push(Test::Class(n));
                weight.1 += 1;
                rest = after;
            }
            '[' => {
                let end = rest.find(']').ok_or(Skip::Unknown)?;
                let inside = &rest[1..end];
                weight.1 += 1;
                tests.push(match inside.split_once('=') {
                    None => Test::Attr(inside.trim().to_ascii_lowercase(), ' ', String::new()),
                    Some((n, v)) => {
                        let op = n.chars().last().filter(|c| matches!(c, '^' | '$' | '*' | '~' | '|')).unwrap_or('=');
                        let v = v.trim();
                        let v = v.strip_suffix(" i").unwrap_or(v).trim().trim_matches(['"', '\'']);
                        Test::Attr(n.trim_end_matches(['^', '$', '*', '~', '|']).trim().to_ascii_lowercase(), op, v.into())
                    }
                });
                rest = &rest[end + 1..];
            }
            ':' => {
                let double = rest.starts_with("::");
                let (n, mut after) = name(rest[1..].trim_start_matches(':'));
                let mut inside = "";
                if after.starts_with('(') {
                    let end = closing(after);
                    inside = after[1..end].trim();
                    after = after.get(end + 1..).unwrap_or("");
                }
                rest = after;
                match n.as_str() {
                    "before" | "after" => {
                        *part = if n == "before" { Part::Before } else { Part::After };
                        weight.2 += 1;
                        any = true;
                        continue;
                    }
                    _ if double => return Err(Skip::State),
                    _ => {}
                }
                if n != "where" && n != "is" && n != "not" {
                    weight.1 += 1;
                }
                let nth = |last: bool, of_type: bool| {
                    let (a, b) = nth(inside)?;
                    Some(Test::Nth { a, b, last, of_type })
                };
                let made = match n.as_str() {
                    "root" => Some(Test::Root),
                    "first-child" => Some(Test::First),
                    "last-child" => Some(Test::Last),
                    "only-child" => Some(Test::Only),
                    "first-of-type" => Some(Test::FirstOfType),
                    "last-of-type" => Some(Test::LastOfType),
                    "empty" => Some(Test::Empty),
                    "checked" => Some(Test::Attr("checked".into(), ' ', String::new())),
                    "disabled" => Some(Test::Attr("disabled".into(), ' ', String::new())),
                    "open" => Some(Test::Attr("open".into(), ' ', String::new())),
                    "link" | "any-link" => Some(Test::Attr("href".into(), ' ', String::new())),
                    "enabled" | "defined" | "read-only" | "read-write" => Some(Test::Is(vec![Vec::new()])),
                    "nth-child" => nth(false, false),
                    "nth-last-child" => nth(true, false),
                    "nth-of-type" => nth(false, true),
                    "nth-last-of-type" => nth(true, true),
                    "not" | "is" | "where" | "matches" => {
                        let mut list = Vec::new();
                        let mut heaviest = (0, 0, 0);
                        for one in split(inside, ',') {
                            let (mut w, mut p) = ((0, 0, 0), Part::Itself);
                            match compound(one, &mut p, &mut w) {
                                Ok((t, "")) if p == Part::Itself => list.push(t),
                                Ok(_) | Err(Skip::Unknown) => return Err(Skip::Unknown),
                                Err(Skip::State) => {}
                            }
                            heaviest = heaviest.max(w);
                        }
                        if n != "where" {
                            *weight = (weight.0 + heaviest.0, weight.1 + heaviest.1, weight.2 + heaviest.2);
                        }
                        Some(if n == "not" { Test::Not(list) } else { Test::Is(list) })
                    }
                    "has" | "host" | "lang" | "dir" => None,
                    _ => return Err(Skip::State),
                };
                tests.push(made.ok_or(Skip::Unknown)?);
            }
            c if c.is_whitespace() || matches!(c, '>' | '+' | '~') => break,
            c if !any && (c.is_alphanumeric() || matches!(c, '-' | '_' | '\\')) => {
                let (n, after) = name(rest);
                tests.push(Test::Tag(n.to_ascii_lowercase()));
                weight.2 += 1;
                rest = after;
            }
            _ => return Err(Skip::Unknown),
        }
        any = true;
    }
    if any { Ok((tests, rest)) } else { Err(Skip::Unknown) }
}

fn nth(text: &str) -> Option<(i32, i32)> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    let number = |t: &str| t.parse::<i32>().ok().filter(|v| v.abs() < 100_000);
    match text.as_str() {
        "odd" => Some((2, 1)),
        "even" => Some((2, 0)),
        t => match t.split_once('n') {
            None => Some((0, number(t)?)),
            Some((a, b)) => Some((
                match a {
                    "" | "+" => 1,
                    "-" => -1,
                    a => number(a)?,
                },
                if b.is_empty() { 0 } else { number(b)? },
            )),
        },
    }
}

/// The place of the bracket that closes the one at the start.
fn closing(text: &str) -> usize {
    let mut depth = 0_usize;
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    text.len()
}

fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("/*") {
        out.push_str(&rest[..at]);
        out.push(' ');
        rest = rest[at + 2..].find("*/").map_or("", |i| &rest[at + 2 + i + 2..]);
    }
    out.push_str(rest);
    out
}

enum Piece<'a> {
    Line(&'a str),
    Block(&'a str, &'a str),
}

/// Statements and blocks on the outer level of `text`.
fn parts(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let (mut from, mut braces, mut round, mut quote, mut head) = (0, 0_usize, 0_usize, None, 0);
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if c == q || c == '\n' {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' => round += 1,
            ')' => round = round.saturating_sub(1),
            '{' => {
                if braces == 0 {
                    head = i;
                }
                braces += 1;
                round = 0;
            }
            '}' => {
                round = 0;
                if braces == 1 {
                    out.push(Piece::Block(text[from..head].trim(), &text[head + 1..i]));
                    from = i + 1;
                } else if braces == 0 {
                    from = i + 1;
                }
                braces = braces.saturating_sub(1);
            }
            ';' if braces == 0 && round == 0 => {
                out.push(Piece::Line(text[from..i].trim()));
                from = i + 1;
            }
            _ => {}
        }
    }
    if braces > 0 {
        out.push(Piece::Block(text[from..head].trim(), &text[head + 1..]));
    } else if !text[from..].trim().is_empty() {
        out.push(Piece::Line(text[from..].trim()));
    }
    out
}

/// Files that `@import` names.
pub fn imports(text: &str) -> Vec<String> {
    let text = without_comments(text);
    let of = |p: &Piece| match p {
        Piece::Line(l) => l.strip_prefix("@import").map(|l| {
            let l = l.trim();
            values::url(l).unwrap_or_else(|| l.split_whitespace().next().unwrap_or_default().trim_matches(['"', '\'']).to_string())
        }),
        Piece::Block(..) => None,
    };
    parts(&text).iter().filter_map(of).collect()
}

pub fn declarations(text: &str) -> Vec<Decl> {
    parts(text)
        .iter()
        .filter_map(|p| {
            let Piece::Line(line) = p else { return None };
            let (name, value) = line.split_once(':')?;
            let name = name.trim();
            let mut value = value.trim();
            let mut important = false;
            if let Some((v, word)) = value.rsplit_once('!')
                && word.trim().eq_ignore_ascii_case("important")
            {
                (value, important) = (v.trim(), true);
            }
            let name = if name.starts_with("--") { name.to_string() } else { name.to_ascii_lowercase() };
            Some(Decl { name: name.into(), value: value.into(), important })
        })
        .collect()
}

/// Whether a media query holds on a light screen with a mouse.
pub fn media(query: &str, screen: Screen) -> bool {
    split(query, ',').iter().any(|q| {
        let q = q.trim().to_ascii_lowercase();
        let (q, turned) = match q.strip_prefix("not ") {
            Some(q) => (q.to_string(), true),
            None => (q, false),
        };
        let q = q.strip_prefix("only ").unwrap_or(&q);
        let any = q.split(" or ").any(|q| q.split(" and ").all(|c| condition(c.trim(), screen)));
        any != turned
    }) || query.trim().is_empty()
}

fn condition(text: &str, screen: Screen) -> bool {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("not ") {
        return !condition(rest, screen);
    }
    let Some(inside) = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) else { return matches!(text, "screen" | "all") };
    let inside = inside.trim();
    if inside.starts_with('(') {
        return condition(inside, screen);
    }
    let ctx = Ctx { font: 16., root: 16., screen };
    let px = |t: &str| values::length(t.trim(), &ctx).map(|l| l.px);
    let side = |n: &str| match n.trim() {
        "width" => Some(screen.width),
        "height" => Some(screen.height),
        _ => None,
    };
    if let Some((name, value)) = inside.split_once(':') {
        let (name, value) = (name.trim(), value.trim());
        return match name {
            "min-width" => px(value).is_some_and(|v| screen.width >= v),
            "max-width" => px(value).is_some_and(|v| screen.width <= v),
            "min-height" => px(value).is_some_and(|v| screen.height >= v),
            "max-height" => px(value).is_some_and(|v| screen.height <= v),
            "orientation" => (value == "landscape") == (screen.width >= screen.height),
            "prefers-color-scheme" => value == "light",
            "prefers-reduced-motion" => value == "reduce",
            "prefers-contrast" | "prefers-reduced-transparency" => value == "no-preference",
            "hover" | "any-hover" => value == "hover",
            "pointer" | "any-pointer" => value == "fine",
            _ => false,
        };
    }
    // (width >= 600px), (400px <= width < 900px)
    let mut terms: Vec<(&str, &str)> = Vec::new();
    let mut rest = inside;
    while let Some(i) = rest.find(['<', '>', '=']) {
        let len = if rest[i + 1..].starts_with('=') { 2 } else { 1 };
        terms.push((rest[..i].trim(), &rest[i..i + len]));
        rest = &rest[i + len..];
    }
    if terms.is_empty() {
        return matches!(inside, "hover" | "color" | "width" | "height");
    }
    terms.push((rest.trim(), ""));
    terms.windows(2).all(|w| {
        let value = |t: &str| side(t).or_else(|| px(t));
        let (Some(a), Some(b)) = (value(w[0].0), value(w[1].0)) else { return false };
        match w[0].1 {
            "<" => a < b,
            "<=" => a <= b,
            ">" => a > b,
            ">=" => a >= b,
            _ => a == b,
        }
    })
}

/// The value with every `var()` filled in, or nothing when one has no value.
pub fn fill_in(value: &str, vars: &Vars) -> Option<Rc<str>> {
    fn go(value: &str, vars: &Vars, depth: usize, room: &mut usize) -> Option<String> {
        *room = room.checked_sub(1)?;
        let mut out = String::new();
        let mut rest = value;
        while let Some(at) = rest.find("var(") {
            out.push_str(&rest[..at]);
            let body = &rest[at + 3..];
            let end = closing(body);
            let inside = body.get(1..end)?;
            let (name, fallback) = match inside.split_once(',') {
                Some((n, f)) => (n.trim(), Some(f)),
                None => (inside.trim(), None),
            };
            let found = if depth > 0 { vars.get(name).and_then(|v| go(v, vars, depth - 1, room)) } else { None };
            let text = match found {
                Some(t) => t,
                None if depth > 0 => go(fallback?.trim(), vars, depth - 1, room)?,
                None => return None,
            };
            *room = room.checked_sub(text.len() + 1)?;
            out.push_str(&text);
            rest = body.get(end + 1..).unwrap_or("");
        }
        out.push_str(rest);
        Some(out)
    }
    if !value.contains("var(") {
        return Some(value.into());
    }
    go(value, vars, 20, &mut { MAX_VALUE }).map(|v| v.trim().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html_import::dom;

    const SCREEN: Screen = Screen { width: 1000., height: 800. };

    fn color(css: &str, html: &str) -> Option<String> {
        let dom = dom::parse(html);
        let mut sheet = Sheet::new(SCREEN);
        sheet.read(css, &mut Report::default());
        let target = dom.all.iter().position(|e| e.attr("t").is_some()).unwrap();
        sheet.matching(&dom, target, Part::Itself).1.last().map(|d| d.value.to_string())
    }

    #[test]
    fn the_stronger_and_then_the_later_rule_wins() {
        let html = "<div class='a b' id=x><p>1</p><p class='c d' t data-k='one two'>2</p><p>3</p></div>";
        for (css, wins) in [
            ("p{color:1} .c{color:2} p{color:3}", "2"),
            (".c{color:1} .d{color:2}", "2"),
            ("#x p{color:1} .a .c.d{color:2}", "1"),
            ("p{color:1 !important} #x .c{color:2}", "1"),
            ("div > p{color:1} p > p{color:2}", "1"),
            ("p + p{color:1} p + p + p{color:2}", "1"),
            ("p:nth-child(2n){color:1} p:nth-child(odd){color:2}", "1"),
            ("p:not(.c){color:2} p:not(.z){color:1}", "1"),
            ("[data-k~=two]{color:1} [data-k=two]{color:2}", "1"),
            ("p:hover{color:2} h1, p{color:1}", "1"),
            (".a{ .c{color:1} &.z .c{color:2} }", "1"),
            ("@media (min-width: 900px) and (max-width: 1100px){p{color:1}} @media (width > 1100px){.c{color:2}}", "1"),
            ("@layer one, two; @layer two{p{color:1}} @layer one{#x .c{color:2}}", "1"),
            ("p{color:1} @layer one{#x .c{color:2}}", "1"),
            ("p::before{color:2} p{color:1}", "1"),
            ("/* p{color:2} */ p{color:1;}} .z{", "1"),
        ] {
            assert_eq!(color(css, html).as_deref(), Some(wins), "{css}");
        }
    }

    #[test]
    fn names_with_signs_are_read() {
        assert_eq!(color(".md\\:p-4\\.5{color:1}", "<p t class='md:p-4.5'>").as_deref(), Some("1"));
        assert_eq!(color(".\\31 a{color:1}", "<p t class='1a'>").as_deref(), Some("1"));
    }

    #[test]
    fn variables_end() {
        let set = |list: &[(&str, &str)]| -> Vars { Rc::new(list.iter().map(|(a, b)| (Rc::from(*a), Rc::from(*b))).collect()) };
        let vars = set(&[("--a", "1px"), ("--b", "calc(var(--a) + 2px)"), ("--loop", "var(--loop)")]);
        assert_eq!(fill_in("var(--b) var(--none, 3px)", &vars).as_deref(), Some("calc(1px + 2px) 3px"));
        assert_eq!(fill_in("var(--none)", &vars), None);
        assert_eq!(fill_in("var(--loop)", &vars), None);
        let names: Vec<String> = (0..40).map(|i| format!("--v{i}")).collect();
        let bodies: Vec<String> = (0..40).map(|i| format!("var(--v{0}) var(--v{0})", i + 1)).collect();
        let mut laughs: Vec<(&str, &str)> = names.iter().zip(&bodies).map(|(a, b)| (a.as_str(), b.as_str())).collect();
        laughs[15].1 = "hahahahahahahahahahahahahahahahahahahahahahahahahahahahahaha";
        assert_eq!(fill_in("var(--v0)", &set(&laughs)), None);
    }

    #[test]
    fn broken_sheets_are_read_to_the_end() {
        let mut sheet = Sheet::new(SCREEN);
        for bad in
            ["{", "}", "a{", "@media", "@media {", "a:not(", "[", ":", "a>", "é{é:é}", "\\", "a{b:\"", &"a{".repeat(5000), "a:nth-child(99999999999n){b:c}"]
        {
            sheet.read(bad, &mut Report::default());
        }
    }
}
