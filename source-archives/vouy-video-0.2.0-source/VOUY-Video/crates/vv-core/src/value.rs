use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

/// A parameter value. In JSON: a boolean, a number, an array of numbers or a string.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Num(f64),
    Vec(Vec<f64>),
    Text(String),
}

impl Value {
    pub fn num(&self) -> f64 {
        match self {
            Value::Bool(b) => *b as i32 as f64,
            Value::Num(n) => *n,
            Value::Vec(v) => v.first().copied().unwrap_or(0.0),
            Value::Text(t) => t.parse().unwrap_or(0.0),
        }
    }

    pub fn bool(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Text(t) => t == "true",
            v => v.num() != 0.0,
        }
    }

    pub fn point(&self) -> [f64; 2] {
        match self {
            Value::Vec(v) => [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0)],
            v => [v.num(), v.num()],
        }
    }

    /// Red, green, blue, alpha from 0 to 1. Accepts `#rgb`, `#rrggbb` and `#rrggbbaa`.
    pub fn color(&self) -> [f32; 4] {
        match self {
            Value::Vec(v) => {
                let g = |i: usize, d: f64| v.get(i).copied().unwrap_or(d) as f32;
                [g(0, 0.0), g(1, 0.0), g(2, 0.0), g(3, 1.0)]
            }
            Value::Text(t) => parse_color(t).unwrap_or([0.0, 0.0, 0.0, 1.0]),
            v => [v.num() as f32, v.num() as f32, v.num() as f32, 1.0],
        }
    }

    pub fn text(&self) -> String {
        match self {
            Value::Text(t) => t.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Num(n) => n.to_string(),
            Value::Vec(v) => v.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","),
        }
    }

    pub fn list(&self) -> Vec<f64> {
        match self {
            Value::Vec(v) => v.clone(),
            v => vec![v.num()],
        }
    }

    pub fn mix(&self, other: &Value, t: f64) -> Value {
        match (self, other) {
            (Value::Num(a), Value::Num(b)) => Value::Num(a + (b - a) * t),
            (Value::Vec(a), Value::Vec(b)) if a.len() == b.len() => {
                Value::Vec(a.iter().zip(b).map(|(a, b)| a + (b - a) * t).collect())
            }
            _ => match (self.as_color(), other.as_color()) {
                (Some(a), Some(b)) => Value::Vec(a.iter().zip(b).map(|(a, b)| *a as f64 + (b - a) as f64 * t).collect()),
                _ if t < 1.0 => self.clone(),
                _ => other.clone(),
            },
        }
    }

    /// The colour, for values that can only be one: `#rrggbb` and lists of three or four numbers.
    fn as_color(&self) -> Option<[f32; 4]> {
        match self {
            Value::Text(t) => parse_color(t),
            Value::Vec(v) if (3..=4).contains(&v.len()) => Some(self.color()),
            _ => None,
        }
    }

    pub fn is_finite(&self) -> bool {
        match self {
            Value::Num(n) => n.is_finite(),
            Value::Vec(v) => v.iter().all(|n| n.is_finite()),
            _ => true,
        }
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Num(v)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Num(v as f64)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Text(v.into())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Text(v)
    }
}
impl From<[f64; 2]> for Value {
    fn from(v: [f64; 2]) -> Self {
        Value::Vec(v.to_vec())
    }
}
impl From<[f64; 4]> for Value {
    fn from(v: [f64; 4]) -> Self {
        Value::Vec(v.to_vec())
    }
}
impl From<Vec<f64>> for Value {
    fn from(v: Vec<f64>) -> Self {
        Value::Vec(v)
    }
}

pub fn parse_color(text: &str) -> Option<[f32; 4]> {
    let h = text.trim().strip_prefix('#')?;
    if !h.is_ascii() {
        return None;
    }
    let wide: String = match h.len() {
        3 | 4 => h.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => h.into(),
        _ => return None,
    };
    let b = |i: usize| u8::from_str_radix(wide.get(i..i + 2)?, 16).ok().map(|v| v as f32 / 255.0);
    Some([b(0)?, b(2)?, b(4)?, if wide.len() == 8 { b(6)? } else { 1.0 }])
}

/// How a keyframe leaves toward the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    Hold,
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    ExpoIn,
    ExpoOut,
    ExpoInOut,
    BackIn,
    BackOut,
    BackInOut,
    ElasticOut,
    BounceOut,
    /// A CSS style cubic with handles `[x1, y1, x2, y2]`.
    Bezier([f64; 4]),
    /// A damped spring that settles on the next value.
    Spring { stiffness: f64, damping: f64 },
}

impl Ease {
    pub const PRESETS: [(&'static str, Ease); 13] = [
        ("Hold", Ease::Hold),
        ("Linear", Ease::Linear),
        ("Ease in", Ease::EaseIn),
        ("Ease out", Ease::EaseOut),
        ("Ease in and out", Ease::EaseInOut),
        ("Expo in", Ease::ExpoIn),
        ("Expo out", Ease::ExpoOut),
        ("Expo in and out", Ease::ExpoInOut),
        ("Back in", Ease::BackIn),
        ("Back out", Ease::BackOut),
        ("Back in and out", Ease::BackInOut),
        ("Elastic", Ease::ElasticOut),
        ("Bounce", Ease::BounceOut),
    ];

    /// The handles used when a preset is opened in the curve editor.
    pub fn handles(self) -> [f64; 4] {
        match self {
            Ease::EaseIn => [0.42, 0.0, 1.0, 1.0],
            Ease::EaseOut => [0.0, 0.0, 0.58, 1.0],
            Ease::EaseInOut => [0.42, 0.0, 0.58, 1.0],
            Ease::ExpoIn => [0.7, 0.0, 0.84, 0.0],
            Ease::ExpoOut => [0.16, 1.0, 0.3, 1.0],
            Ease::ExpoInOut => [0.87, 0.0, 0.13, 1.0],
            Ease::BackIn => [0.36, 0.0, 0.66, -0.56],
            Ease::BackOut => [0.34, 1.56, 0.64, 1.0],
            Ease::BackInOut => [0.68, -0.6, 0.32, 1.6],
            Ease::Bezier(h) => h,
            _ => [0.0, 0.0, 1.0, 1.0],
        }
    }

    pub fn at(self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        match self {
            Ease::Hold => 0.0,
            Ease::Linear => t,
            Ease::ElasticOut => {
                let c = std::f64::consts::TAU / 3.0;
                2f64.powf(-10.0 * t) * ((t * 10.0 - 0.75) * c).sin() + 1.0
            }
            Ease::BounceOut => {
                let (n, d) = (7.5625, 2.75);
                if t < 1.0 / d {
                    n * t * t
                } else if t < 2.0 / d {
                    let t = t - 1.5 / d;
                    n * t * t + 0.75
                } else if t < 2.5 / d {
                    let t = t - 2.25 / d;
                    n * t * t + 0.9375
                } else {
                    let t = t - 2.625 / d;
                    n * t * t + 0.984375
                }
            }
            Ease::Spring { stiffness, damping } => {
                let w = stiffness.max(1.0).sqrt();
                let z = (damping / (2.0 * w)).clamp(0.05, 0.999);
                let wd = w * (1.0 - z * z).sqrt();
                let x = t * std::f64::consts::TAU / w * 3.0;
                1.0 - (-z * w * x).exp() * ((wd * x).cos() + z * w / wd * (wd * x).sin())
            }
            e => {
                let h = e.handles();
                cubic_bezier(h[0], h[1], h[2], h[3], t)
            }
        }
    }
}

pub fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    let (x1, x2) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
    let f = |a: f64, b: f64, t: f64| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut lo, mut hi, mut t) = (0.0, 1.0, x);
    for _ in 0..40 {
        let v = f(x1, x2, t);
        if (v - x).abs() < 1e-7 {
            break;
        }
        if v < x {
            lo = t;
        } else {
            hi = t;
        }
        let u = 1.0 - t;
        let d = 3.0 * u * u * x1 + 6.0 * u * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2);
        let next = t - (v - x) / d;
        t = if d.abs() > 1e-6 && next > lo && next < hi { next } else { (lo + hi) / 2.0 };
    }
    f(y1, y2, t)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Frames from the start of the clip.
    pub t: i64,
    pub v: Value,
    #[serde(default, skip_serializing_if = "is_linear")]
    pub ease: Ease,
}

fn is_linear(e: &Ease) -> bool {
    *e == Ease::Linear
}

/// A value that may be animated by keyframes and shaped by an expression.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub value: Value,
    pub keys: Vec<Key>,
    pub expr: Option<String>,
    /// Frames that were cut off before frame 0. The expression counts them, so a cut does not make it start again.
    pub from: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged, expecting = "a setting is a number, true or false, text, a colour such as \"#ff8800\", a list of numbers, or {\"keys\": [{\"t\": 0, \"v\": 1}]}")]
enum ParamRepr {
    Full {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<Value>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        keys: Vec<Key>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expr: Option<String>,
        #[serde(default, skip_serializing_if = "none")]
        from: i64,
    },
    Plain(Value),
    /// A curve written as [[x, y], [x, y]].
    Pairs(Vec<[f64; 2]>),
}

fn none(v: &i64) -> bool {
    *v == 0
}

impl Serialize for Param {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.keys.is_empty() && self.expr.is_none() {
            self.value.serialize(s)
        } else {
            ParamRepr::Full { value: Some(self.value.clone()), keys: self.keys.clone(), expr: self.expr.clone(), from: self.from }.serialize(s)
        }
    }
}

impl<'de> Deserialize<'de> for Param {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match ParamRepr::deserialize(d)? {
            ParamRepr::Plain(value) => value.into(),
            ParamRepr::Pairs(v) => Value::Vec(v.into_iter().flatten().collect()).into(),
            ParamRepr::Full { value, mut keys, expr, from } => {
                keys.sort_by_key(|k| k.t);
                let value = value.or_else(|| keys.first().map(|k| k.v.clone())).unwrap_or(Value::Num(0.0));
                Param { value, keys, expr, from }
            }
        })
    }
}

impl<T: Into<Value>> From<T> for Param {
    fn from(v: T) -> Self {
        Param { value: v.into(), keys: vec![], expr: None, from: 0 }
    }
}

impl Param {
    pub fn animated(&self) -> bool {
        !self.keys.is_empty() || self.expr.is_some()
    }

    /// The value at `frame`, which may be fractional for motion blur and curves.
    pub fn at(&self, frame: f64, fps: f64) -> Value {
        let base = self.keyed(frame);
        match &self.expr {
            Some(e) => crate::expr::apply(e, &base, frame + self.from as f64, fps).unwrap_or(base),
            None => base,
        }
    }

    fn keyed(&self, frame: f64) -> Value {
        let k = &self.keys;
        if k.is_empty() {
            return self.value.clone();
        }
        if frame <= k[0].t as f64 {
            return k[0].v.clone();
        }
        let last = &k[k.len() - 1];
        if frame >= last.t as f64 {
            return last.v.clone();
        }
        let i = k.partition_point(|x| x.t as f64 <= frame) - 1;
        let (a, b) = (&k[i], &k[i + 1]);
        let t = (frame - a.t as f64) / (b.t - a.t).max(1) as f64;
        a.v.mix(&b.v, a.ease.at(t))
    }

    pub fn set_key(&mut self, t: i64, v: Value, ease: Option<Ease>) {
        match self.keys.binary_search_by_key(&t, |k| k.t) {
            Ok(i) => {
                self.keys[i].v = v;
                if let Some(e) = ease {
                    self.keys[i].ease = e;
                }
            }
            Err(i) => {
                let inherited = if i > 0 { self.keys[i - 1].ease } else { Ease::EaseInOut };
                self.keys.insert(i, Key { t, v, ease: ease.unwrap_or(inherited) });
            }
        }
    }

    pub fn shift(&mut self, by: i64) {
        for k in &mut self.keys {
            k.t = k.t.saturating_add(by);
        }
    }
}

pub type ParamMap = BTreeMap<String, Param>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_hits_both_ends() {
        for (name, e) in Ease::PRESETS {
            assert_eq!(e.at(0.0), 0.0, "{name}");
            assert_eq!(e.at(1.0), 1.0, "{name}");
        }
        assert!((cubic_bezier(0.42, 0.0, 0.58, 1.0, 0.5) - 0.5).abs() < 1e-6);
        assert!((cubic_bezier(0.25, 0.1, 0.25, 1.0, 0.5) - 0.8024).abs() < 1e-3);
    }

    #[test]
    fn keys_interpolate_and_hold() {
        let mut p = Param::from(0.0);
        p.set_key(10, 100.0.into(), Some(Ease::Linear));
        p.set_key(20, 200.0.into(), Some(Ease::Hold));
        p.set_key(30, 0.0.into(), None);
        assert_eq!(p.at(0.0, 30.0), Value::Num(100.0));
        assert_eq!(p.at(15.0, 30.0), Value::Num(150.0));
        assert_eq!(p.at(29.0, 30.0), Value::Num(200.0));
        assert_eq!(p.at(30.0, 30.0), Value::Num(0.0));
    }

    #[test]
    fn json_is_compact() {
        let p = Param::from([1.0, 2.0]);
        assert_eq!(serde_json::to_string(&p).unwrap(), "[1.0,2.0]");
        let q: Param = serde_json::from_str(r#"{"keys":[{"t":9,"v":2},{"t":0,"v":1,"ease":"ease_in_out"}]}"#).unwrap();
        assert_eq!(q.keys[0].t, 0);
        assert_eq!(q.value, Value::Num(1.0));
        let b: Param = serde_json::from_str(r#"{"keys":[{"t":0,"v":1,"ease":{"bezier":[0.1,0.2,0.3,0.4]}}]}"#).unwrap();
        assert_eq!(b.keys[0].ease, Ease::Bezier([0.1, 0.2, 0.3, 0.4]));
        assert_eq!(serde_json::from_str::<Param>(&serde_json::to_string(&b).unwrap()).unwrap(), b);
        let pairs: Param = serde_json::from_str("[[0,0],[0.5,0.7],[1,1]]").unwrap();
        assert_eq!(pairs.value, Value::Vec(vec![0.0, 0.0, 0.5, 0.7, 1.0, 1.0]));
        let wrong = serde_json::from_str::<Param>("[[0,0],[1]]").unwrap_err().to_string();
        assert!(wrong.contains("a list of numbers"), "{wrong}");
    }

    #[test]
    fn colours_written_as_text_blend_between_keyframes() {
        let (a, b) = (Value::from("#000000"), Value::from("#ff8000"));
        let half = a.mix(&b, 0.5).color();
        assert!((half[0] - 0.5).abs() < 1e-3 && (half[1] - 0.251).abs() < 1e-3 && half[2] == 0.0 && half[3] == 1.0, "{half:?}");
        assert_eq!(b.mix(&Value::Vec(vec![1.0, 1.0, 1.0]), 1.0).color(), [1.0; 4]);
        assert_eq!(Value::from("left").mix(&Value::from("right"), 0.9), Value::from("left"), "other words still jump");
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#fff"), Some([1.0; 4]));
        assert_eq!(parse_color("#ff000080").unwrap()[3], 128.0 / 255.0);
        assert_eq!(parse_color("#é1234"), None);
        assert_eq!(parse_color("red"), None);
    }
}
