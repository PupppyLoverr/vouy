//! A small, side-effect free expression language for parameters.
//!
//! Variables: `value`, `x`, `y`, `time`, `frame`, `fps`, `index`, `pi`.
//! Functions: `sin cos tan abs floor ceil round sqrt exp min max clamp lerp smooth step mod pow
//! noise random wiggle(freq, amount) pulse(freq) beat(bpm) loop(seconds)`.
//! For points and colours the expression runs once per component; `index` is the component.

use crate::value::Value;
use std::cell::Cell;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Id(String),
    Op(&'static str),
}

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            let t: String = c[st..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| format!("'{t}' is not a number"))?));
        } else if ch.is_alphabetic() || ch == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Id(c[st..i].iter().collect()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            const OPS2: [&str; 6] = ["<=", ">=", "==", "!=", "&&", "||"];
            const OPS1: [&str; 13] = ["+", "-", "*", "/", "%", "(", ")", ",", "<", ">", "?", ":", "^"];
            if let Some(o) = OPS2.iter().find(|o| **o == two) {
                out.push(Tok::Op(o));
                i += 2;
            } else if let Some(o) = OPS1.iter().find(|o| o.starts_with(ch)) {
                out.push(Tok::Op(o));
                i += 1;
            } else {
                return Err(format!("unexpected '{ch}'"));
            }
        }
    }
    Ok(out)
}

struct Env<'a> {
    value: &'a [f64],
    index: usize,
    frame: f64,
    fps: f64,
}

struct Parser<'a> {
    t: &'a [Tok],
    i: usize,
    env: &'a Env<'a>,
    depth: Cell<u32>,
}

type R = Result<f64, String>;

impl Parser<'_> {
    fn eat(&mut self, op: &str) -> bool {
        if matches!(self.t.get(self.i), Some(Tok::Op(o)) if *o == op) {
            self.i += 1;
            return true;
        }
        false
    }

    fn need(&mut self, op: &str) -> Result<(), String> {
        if self.eat(op) { Ok(()) } else { Err(format!("expected '{op}'")) }
    }

    fn ternary(&mut self) -> R {
        self.depth.set(self.depth.get() + 1);
        if self.depth.get() > 64 {
            return Err("the expression is nested too deeply".into());
        }
        let c = self.binary(0)?;
        let r = if self.eat("?") {
            let a = self.ternary()?;
            self.need(":")?;
            let b = self.ternary()?;
            if c != 0.0 { a } else { b }
        } else {
            c
        };
        self.depth.set(self.depth.get() - 1);
        Ok(r)
    }

    fn binary(&mut self, level: usize) -> R {
        const LEVELS: [&[&str]; 5] = [&["||"], &["&&"], &["<", ">", "<=", ">=", "==", "!="], &["+", "-"], &["*", "/", "%"]];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut a = self.binary(level + 1)?;
        while let Some(op) = LEVELS[level].iter().find(|o| matches!(self.t.get(self.i), Some(Tok::Op(x)) if x == *o)) {
            self.i += 1;
            let b = self.binary(level + 1)?;
            let f = |v: bool| v as i32 as f64;
            a = match *op {
                "||" => f(a != 0.0 || b != 0.0),
                "&&" => f(a != 0.0 && b != 0.0),
                "<" => f(a < b),
                ">" => f(a > b),
                "<=" => f(a <= b),
                ">=" => f(a >= b),
                "==" => f(a == b),
                "!=" => f(a != b),
                "+" => a + b,
                "-" => a - b,
                "*" => a * b,
                "/" => {
                    if b == 0.0 {
                        0.0
                    } else {
                        a / b
                    }
                }
                _ => {
                    if b == 0.0 {
                        0.0
                    } else {
                        a.rem_euclid(b)
                    }
                }
            };
        }
        Ok(a)
    }

    fn unary(&mut self) -> R {
        if self.eat("-") {
            return Ok(-self.unary()?);
        }
        let a = self.atom()?;
        if self.eat("^") {
            return Ok(a.powf(self.unary()?));
        }
        Ok(a)
    }

    fn atom(&mut self) -> R {
        let tok = self.t.get(self.i).cloned().ok_or("the expression ends too early")?;
        self.i += 1;
        match tok {
            Tok::Num(n) => Ok(n),
            Tok::Op("(") => {
                let v = self.ternary()?;
                self.need(")")?;
                Ok(v)
            }
            Tok::Id(name) => {
                if self.eat("(") {
                    let mut a = vec![];
                    if !self.eat(")") {
                        loop {
                            a.push(self.ternary()?);
                            if self.eat(")") {
                                break;
                            }
                            self.need(",")?;
                        }
                    }
                    return self.call(&name, &a);
                }
                let e = self.env;
                Ok(match name.as_str() {
                    "value" => e.value[e.index],
                    "x" => e.value[0],
                    "y" => e.value.get(1).copied().unwrap_or(e.value[0]),
                    "time" | "t" => e.frame / e.fps,
                    "frame" => e.frame,
                    "fps" => e.fps,
                    "index" => e.index as f64,
                    "pi" => std::f64::consts::PI,
                    _ => return Err(format!("'{name}' is not a known variable")),
                })
            }
            t => Err(format!("unexpected {t:?}")),
        }
    }

    fn call(&self, name: &str, a: &[f64]) -> R {
        let want = |n: usize| if a.len() == n { Ok(()) } else { Err(format!("{name} takes {n} values")) };
        let time = self.env.frame / self.env.fps;
        let seed = self.env.index as u32;
        Ok(match name {
            "sin" | "cos" | "tan" | "abs" | "floor" | "ceil" | "round" | "sqrt" | "exp" | "noise" | "random" | "pulse" | "beat" | "loop" | "smooth" => {
                want(1)?;
                let v = a[0];
                match name {
                    "sin" => v.sin(),
                    "cos" => v.cos(),
                    "tan" => v.tan(),
                    "abs" => v.abs(),
                    "floor" => v.floor(),
                    "ceil" => v.ceil(),
                    "round" => v.round(),
                    "sqrt" => v.max(0.0).sqrt(),
                    "exp" => v.min(700.0).exp(),
                    "noise" => noise(v, seed),
                    "random" => hash(v.to_bits() as u32 ^ (v.to_bits() >> 32) as u32, seed),
                    "pulse" => ((time * v).fract() < 0.5) as i32 as f64,
                    "beat" => (-(time * v / 60.0).fract() * 5.0).exp(),
                    "loop" => {
                        if v > 0.0 {
                            time.rem_euclid(v) / v
                        } else {
                            0.0
                        }
                    }
                    _ => {
                        let v = v.clamp(0.0, 1.0);
                        v * v * (3.0 - 2.0 * v)
                    }
                }
            }
            "wiggle" => {
                want(2)?;
                self.env.value[self.env.index] + noise(time * a[0], seed.wrapping_mul(7919).wrapping_add(13)) * a[1]
            }
            "min" => a.iter().copied().fold(f64::INFINITY, f64::min),
            "max" => a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            "step" => {
                want(2)?;
                (a[1] >= a[0]) as i32 as f64
            }
            "mod" => {
                want(2)?;
                if a[1] == 0.0 { 0.0 } else { a[0].rem_euclid(a[1]) }
            }
            "pow" => {
                want(2)?;
                a[0].powf(a[1])
            }
            "clamp" => {
                want(3)?;
                a[0].max(a[1]).min(a[2])
            }
            "lerp" => {
                want(3)?;
                a[0] + (a[1] - a[0]) * a[2]
            }
            _ => return Err(format!("'{name}' is not a known function")),
        })
    }
}

/// A repeatable number from 0 to 1.
pub fn hash(a: u32, b: u32) -> f64 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ 0x27D4_EB2F;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h as f64 / u32::MAX as f64
}

/// Smooth noise from -1 to 1.
pub fn noise(x: f64, seed: u32) -> f64 {
    let i = x.floor();
    let f = x - i;
    let g = |n: f64| hash(n as i64 as u32, seed) * 2.0 - 1.0;
    let (p0, p1, p2, p3) = (g(i - 1.0), g(i), g(i + 1.0), g(i + 2.0));
    let v = p1 + 0.5 * f * (p2 - p0 + f * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + f * (3.0 * (p1 - p2) + p3 - p0)));
    v.clamp(-1.0, 1.0)
}

fn run(tokens: &[Tok], env: &Env) -> R {
    let mut p = Parser { t: tokens, i: 0, env, depth: Cell::new(0) };
    let v = p.ternary()?;
    if p.i != tokens.len() {
        return Err("there is text after the expression".into());
    }
    Ok(if v.is_finite() { v } else { 0.0 })
}

/// Checks an expression without needing a clip.
pub fn check(text: &str) -> Result<(), String> {
    if text.len() > 2000 {
        return Err("the expression is too long".into());
    }
    run(&lex(text)?, &Env { value: &[1.0, 1.0], index: 0, frame: 1.0, fps: 30.0 }).map(|_| ())
}

pub fn apply(text: &str, base: &Value, frame: f64, fps: f64) -> Result<Value, String> {
    let list = match base {
        Value::Num(n) => vec![*n],
        Value::Vec(v) if !v.is_empty() => v.clone(),
        _ => return Ok(base.clone()),
    };
    let tokens = lex(text)?;
    let out = (0..list.len()).map(|index| run(&tokens, &Env { value: &list, index, frame, fps })).collect::<Result<Vec<_>, _>>()?;
    Ok(if matches!(base, Value::Num(_)) { Value::Num(out[0]) } else { Value::Vec(out) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(e: &str) -> f64 {
        apply(e, &Value::Num(10.0), 15.0, 30.0).unwrap().num()
    }

    #[test]
    fn arithmetic() {
        assert_eq!(n("1 + 2 * 3 ^ 2"), 19.0);
        assert_eq!(n("value + time * 100"), 60.0);
        assert_eq!(n("time > 0.4 ? 5 : 6"), 5.0);
        assert_eq!(n("clamp(value, 0, 4)"), 4.0);
        assert_eq!(n("-value"), -10.0);
        assert_eq!(n("1 / 0"), 0.0);
    }

    #[test]
    fn wiggle_is_repeatable_and_bounded() {
        for f in 0..300 {
            let a = apply("wiggle(3, 20)", &Value::Vec(vec![5.0, 5.0]), f as f64, 30.0).unwrap();
            assert_eq!(a, apply("wiggle(3, 20)", &Value::Vec(vec![5.0, 5.0]), f as f64, 30.0).unwrap());
            assert!(a.list().iter().all(|v| (v - 5.0).abs() <= 20.0));
        }
    }

    #[test]
    fn errors_are_plain() {
        assert!(check("1 +").is_err());
        assert!(check("foo(1)").unwrap_err().contains("foo"));
        assert!(check("sin(1, 2)").is_err());
        assert!(check(&"(".repeat(500)).is_err());
        assert!(check("1 2").is_err());
    }
}
