//! Reads tool arguments and describes them as JSON Schema.

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use vv_core::{Id, ParamMap, Rate};

/// One argument: name with `?` when optional, type, explanation.
///
/// Types: text, number, integer, flag, time, id, ids, texts, text or texts, map, any, `a|b|c` for a choice, or `[{...}]` JSON for a list of objects.
pub type Spec = (&'static str, &'static str, &'static str);

fn schema_of(kind: &str, about: &str) -> Value {
    let mut v = match kind {
        "text" => json!({ "type": "string" }),
        "number" => json!({ "type": "number" }),
        "integer" => json!({ "type": "integer" }),
        "flag" => json!({ "type": "boolean" }),
        // How a time is written is explained once, in the instructions of the server.
        "time" => json!({ "type": ["number", "string"] }),
        "id" => json!({ "type": "integer" }),
        "ids" => json!({ "type": "array", "items": { "type": "integer" } }),
        "texts" => json!({ "type": "array", "items": { "type": "string" } }),
        "text or texts" => json!({ "type": ["string", "array"], "items": { "type": "string" } }),
        "numbers" => json!({ "type": "array", "items": { "type": "number" } }),
        "map" => json!({ "type": "object" }),
        "any" => json!({}),
        k if k.starts_with("[{") => json!({ "type": "array", "items": serde_json::from_str::<Value>(&k[1..k.len() - 1]).expect("a valid item schema") }),
        k if k.contains('|') => json!({ "type": "string", "enum": k.split('|').collect::<Vec<_>>() }),
        k => unreachable!("unknown argument type {k}"),
    };
    if !about.is_empty() {
        v["description"] = about.into();
    }
    v
}

pub fn schema(specs: &[Spec], extra: &[Spec]) -> Value {
    let mut properties = Map::new();
    let mut required = vec![];
    for (name, kind, about) in specs.iter().chain(extra) {
        let key = name.trim_end_matches('?');
        properties.insert(key.into(), schema_of(kind, about));
        if !name.ends_with('?') {
            required.push(key);
        }
    }
    let mut v = json!({ "type": "object", "properties": properties, "additionalProperties": false });
    if !required.is_empty() {
        v["required"] = json!(required);
    }
    v
}

pub struct Args<'a>(pub &'a Value);

type R<T> = Result<T, String>;

impl Args<'_> {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key).filter(|v| !v.is_null())
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }

    pub fn need_text(&self, key: &str) -> R<&str> {
        self.text(key).filter(|t| !t.trim().is_empty()).ok_or_else(|| format!("'{key}' is missing."))
    }

    pub fn num(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_f64()
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        let v = self.get(key)?;
        v.as_i64().or_else(|| v.as_f64().map(|n| n.round() as i64))
    }

    pub fn flag(&self, key: &str) -> Option<bool> {
        self.get(key)?.as_bool()
    }

    pub fn is(&self, key: &str) -> bool {
        self.flag(key).unwrap_or(false)
    }

    pub fn id(&self, key: &str) -> R<Id> {
        self.int(key).filter(|n| *n > 0).map(|n| n as Id).ok_or_else(|| format!("'{key}' needs an id, a whole number from an earlier result."))
    }

    pub fn maybe_id(&self, key: &str) -> Option<Id> {
        self.int(key).filter(|n| *n >= 0).map(|n| n as Id)
    }

    pub fn ids(&self, key: &str) -> Vec<Id> {
        match self.get(key) {
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_u64()).collect(),
            Some(v) => v.as_u64().into_iter().collect(),
            None => vec![],
        }
    }

    pub fn need_ids(&self, key: &str) -> R<Vec<Id>> {
        Some(self.ids(key)).filter(|v| !v.is_empty()).ok_or_else(|| format!("'{key}' needs at least one id."))
    }

    pub fn texts(&self, key: &str) -> Vec<String> {
        match self.get(key) {
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            Some(Value::String(s)) => vec![s.clone()],
            _ => vec![],
        }
    }

    pub fn list(&self, key: &str) -> &[Value] {
        self.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }

    /// A typed value, with the reason when it does not fit.
    pub fn read<T: DeserializeOwned>(&self, key: &str) -> R<Option<T>> {
        self.get(key).map(|v| serde_json::from_value(v.clone()).map_err(|e| format!("'{key}' is not right: {e}"))).transpose()
    }

    /// Plain values, or animated ones as `{"value", "keys", "expr"}`. Curves may come as pairs. Keys are written as in
    /// animate, `time` in seconds and `value`, or as they are stored, `t` in frames and `v`.
    pub fn params(&self, key: &str, rate: Rate) -> R<ParamMap> {
        let Some(v) = self.get(key) else { return Ok(ParamMap::new()) };
        let map = v.as_object().ok_or_else(|| format!("'{key}' needs an object with settings, such as {{\"size\": 80}}."))?;
        let clock = Clock { rate, end: 0, playhead: 0 };
        let read = |(k, v): (&String, &Value)| {
            serde_json::from_value(flat(&stored_keys(v, &clock)?))
                .map(|p| (k.clone(), p))
                .map_err(|_| format!("'{key}.{k}' is not right. It takes a number, true or false, a text, a list of numbers such as [0,0, 0.5,0.7, 1,1], or {{\"keys\": [{{\"time\": 0, \"value\": 0}}, {{\"time\": 1, \"value\": 100}}]}} with seconds from the start of the clip. Keys can also give t in frames and v."))
        };
        map.iter().map(read).collect()
    }

    /// Text pairs from an object, for title fields.
    pub fn fields(&self, key: &str) -> Vec<(String, String)> {
        let show = |v: &Value| v.as_str().map_or_else(|| v.to_string(), String::from);
        self.get(key).and_then(Value::as_object).map_or(vec![], |o| o.iter().map(|(k, v)| (k.clone(), show(v))).collect())
    }
}

/// When a key is: `time` in seconds or as text, or `t` in frames. None when the key names neither.
pub fn key_frame(k: &Value, clock: &Clock) -> R<Option<i64>> {
    match (k.get("t").filter(|v| !v.is_null()), k.get("time").filter(|v| !v.is_null())) {
        (Some(t), _) => t.as_f64().map(|f| Some(f.round() as i64)).ok_or_else(|| format!("t is a number of frames, not {t}. Use time for seconds.")),
        (None, Some(time)) => clock.frames(time).map(Some),
        (None, None) => Ok(None),
    }
}

/// The value of a key, under `value` or `v`.
pub fn key_value(k: &Value) -> Option<&Value> {
    k.get("value").or_else(|| k.get("v")).filter(|v| !v.is_null())
}

/// Keys of an animated setting in the names they are stored under.
fn stored_keys(v: &Value, clock: &Clock) -> R<Value> {
    let Some(keys) = v.get("keys").and_then(Value::as_array) else { return Ok(v.clone()) };
    let mut out = v.clone();
    let mut list = vec![];
    for k in keys {
        let Some(o) = k.as_object() else {
            list.push(k.clone());
            continue;
        };
        let mut o = o.clone();
        if let Some(t) = key_frame(k, clock)? {
            o.insert("t".into(), t.into());
        }
        if let Some(value) = key_value(k) {
            o.insert("v".into(), value.clone());
        }
        o.remove("time");
        o.remove("value");
        list.push(Value::Object(o));
    }
    out["keys"] = list.into();
    Ok(out)
}

/// `[[0, 0], [1, 1]]` as `[0, 0, 1, 1]`.
fn flat(v: &Value) -> Value {
    match v.as_array() {
        Some(a) if !a.is_empty() && a.iter().all(Value::is_array) => a.iter().flat_map(|p| p.as_array().cloned().unwrap_or_default()).collect(),
        _ => v.clone(),
    }
}

/// What times count against.
#[derive(Clone, Copy)]
pub struct Clock {
    pub rate: Rate,
    pub end: i64,
    pub playhead: i64,
}

impl Clock {
    pub fn frames(&self, v: &Value) -> R<i64> {
        if let Some(n) = v.as_f64() {
            return Ok(self.rate.frames(n));
        }
        let bad = || format!("I do not understand the time {v}. Give seconds as a number, or text: timecode \"00:01:02:10\", \"1:30\", frames \"120f\", \"end\" or \"playhead\".");
        let t = v.as_str().ok_or_else(bad)?.trim().to_lowercase();
        match t.as_str() {
            "end" => return Ok(self.end),
            "start" => return Ok(0),
            "playhead" | "now" => return Ok(self.playhead),
            _ => {}
        }
        if let Some(n) = t.strip_suffix('f').and_then(|n| n.trim().parse::<i64>().ok()) {
            return Ok(n);
        }
        if let Ok(n) = t.trim_end_matches("sec").trim_end_matches('s').trim().parse::<f64>() {
            return Ok(self.rate.frames(n));
        }
        if t.contains(';') || t.matches(':').count() == 3 {
            return self.rate.parse_timecode(&t).ok_or_else(bad);
        }
        let mut seconds = 0.0;
        for part in t.split(':') {
            seconds = seconds * 60.0 + part.parse::<f64>().map_err(|_| bad())?;
        }
        Ok(self.rate.frames(seconds))
    }

    pub fn seconds(&self, frame: i64) -> f64 {
        round(self.rate.seconds(frame))
    }

    /// The seconds of a time that is given in seconds. None for frames, timecode, "end" and "playhead".
    fn exact(v: &Value) -> Option<f64> {
        if let Some(n) = v.as_f64() {
            return Some(n);
        }
        let t = v.as_str()?.trim().to_lowercase();
        if t.contains(';') || t.matches(':').count() > 2 {
            return None;
        }
        t.trim_end_matches("sec").trim_end_matches('s').trim().split(':').try_fold(0.0, |sum, part| Some(sum * 60.0 + part.parse::<f64>().ok()?))
    }

    /// Frames of something that begins at the frame `at` and lasts `seconds`. `start` is the time that was given for it.
    /// The end is rounded and not the length, so pieces that meet in seconds meet in frames.
    pub fn lasting(&self, start: Option<&Value>, at: i64, seconds: f64) -> i64 {
        // A start before the film is moved to its beginning, and a clip that went somewhere else begins there.
        let from = start.and_then(Self::exact).filter(|t| self.rate.frames(*t) == at).unwrap_or_else(|| self.rate.seconds(at));
        // 12.4 + 8.5 is the 20.9 that the next piece begins at, also where that is half a frame.
        let end = ((from + seconds) * 1e6).round() / 1e6;
        (self.rate.frames(end) - at).max(1)
    }

    /// Like `lasting`, for a length in any form.
    pub fn length(&self, start: Option<&Value>, at: i64, length: &Value) -> R<i64> {
        match Self::exact(length) {
            Some(seconds) => Ok(self.lasting(start, at, seconds)),
            None => Ok(self.frames(length)?.max(1)),
        }
    }
}

/// Three decimals are enough for people and models.
pub fn round(n: f64) -> f64 {
    (n * 1000.0).round() / 1000.0 + 0.0 // never -0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_in_every_form() {
        let c = Clock { rate: Rate::new(30, 1), end: 900, playhead: 45 };
        for (v, want) in [
            (json!(1.5), 45),
            (json!("120f"), 120),
            (json!("00:00:02:10"), 70),
            (json!("1:30"), 2700),
            (json!("0:01:30.5"), 2715),
            (json!("end"), 900),
            (json!("Playhead"), 45),
            (json!("2s"), 60),
        ] {
            assert_eq!(c.frames(&v), Ok(want), "{v}");
        }
        assert!(c.frames(&json!("soon")).is_err());
    }

    #[test]
    fn what_meets_in_seconds_meets_in_frames() {
        for rate in [Rate::new(24, 1), Rate::new(25, 1), Rate::new(30000, 1001), Rate::new(60, 1)] {
            let c = Clock { rate, end: 0, playhead: 0 };
            let mut last = 0;
            for (from, seconds) in [(0.0, 2.3), (2.3, 10.1), (12.4, 8.5), (20.9, 0.07), (20.97, 33.33), (54.3, 0.4), (54.7, 9.2)] {
                let at = c.frames(&json!(from)).unwrap();
                assert_eq!(at, last, "{from} s at {rate:?}");
                last = at + c.lasting(Some(&json!(from)), at, seconds);
                assert_eq!(at + c.length(Some(&json!(format!("{from}s"))), at, &json!(seconds)).unwrap(), last);
            }
        }
        let c = Clock { rate: Rate::new(24, 1), end: 0, playhead: 7 };
        // Frames and timecode are taken as they are, a start in frames is exact, and nothing is shorter than a frame.
        assert_eq!(c.length(Some(&json!(2.3)), 55, &json!("48f")), Ok(48));
        assert_eq!(c.length(Some(&json!("55f")), 55, &json!(1)), Ok(24));
        assert_eq!(c.length(Some(&json!("playhead")), 7, &json!("0:02")), Ok(48));
        assert_eq!(c.length(None, 0, &json!(0)), Ok(1));
        assert!(c.length(None, 0, &json!("long")).is_err());
        // The clip did not go where it was sent, as with placement append: its length counts from where it is.
        assert_eq!(c.lasting(Some(&json!(2.3)), 100, 10.0), 240);
    }

    #[test]
    fn schemas_name_what_is_required() {
        let s = schema(&[("clip", "id", ""), ("mode?", "a|b", "Which.")], &[]);
        assert_eq!(s["required"], json!(["clip"]));
        assert_eq!(s["properties"]["mode"]["enum"], json!(["a", "b"]));
    }
}
