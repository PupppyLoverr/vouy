//! Reading arguments that a model wrote. Unknown fields are refused by name,
//! and numbers, switches and lists are understood when they arrive as text.

use crate::error::ApiError;
use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use std::borrow::Cow;

/// The most values in one call. A message with many small ones takes hundreds
/// of times its size in memory.
pub const MAX_VALUES: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Num(pub f64);

impl<'de> Deserialize<'de> for Num {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let number = match Value::deserialize(input)? {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        };
        number.filter(|n: &f64| n.is_finite()).map(Num).ok_or_else(|| Error::custom("must be a number"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Whole(pub u64);

impl<'de> Deserialize<'de> for Whole {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let Num(n) = Num::deserialize(input).map_err(|_| Error::custom("must be a whole number"))?;
        let ok = n.fract() == 0.0 && (0.0..=9.0e15).contains(&n);
        ok.then_some(Whole(n as u64)).ok_or_else(|| Error::custom("must be a whole number"))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flag(pub bool);

impl<'de> Deserialize<'de> for Flag {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        match Value::deserialize(input)? {
            Value::Bool(b) => Ok(Flag(b)),
            Value::String(s) if s == "true" => Ok(Flag(true)),
            Value::String(s) if s == "false" => Ok(Flag(false)),
            _ => Err(Error::custom("must be true or false")),
        }
    }
}

/// A list, a list written as text, or one thing alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Many<T>(pub Vec<T>);

impl<T> Default for Many<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Many<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(input)?;
        let items = items(&value).map_err(Error::custom)?;
        items.iter().map(|v| T::deserialize(v).map_err(Error::custom)).collect::<Result<_, _>>().map(Many)
    }
}

/// What [`Many`] holds, without a copy.
pub fn items(value: &Value) -> Result<Cow<'_, [Value]>, String> {
    match value {
        Value::Array(items) => Ok(Cow::Borrowed(items)),
        Value::String(s) if s.trim_start().starts_with('[') && s.matches(',').count() >= MAX_VALUES => {
            Err(format!("must be a list with at most {MAX_VALUES} values"))
        }
        Value::String(s) if s.trim_start().starts_with('[') => {
            serde_json::from_str(s).map(Cow::Owned).map_err(|_| "must be a list".into())
        }
        one => Ok(Cow::Borrowed(std::slice::from_ref(one))),
    }
}

/// Tells a field that is left out from one that is set to null.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Maybe<T> {
    #[default]
    Missing,
    Null,
    Set(T),
}

impl<T> Maybe<T> {
    pub fn is_missing(&self) -> bool {
        matches!(self, Maybe::Missing)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Maybe<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        Ok(Option::<T>::deserialize(input)?.map_or(Maybe::Null, Maybe::Set))
    }
}

pub fn read<T: DeserializeOwned>(fields: &Map<String, Value>) -> Result<T, String> {
    parse(fields).map_err(|problem| {
        // The field that is at fault gives the same error without the others.
        let alone = |key: &String| {
            let one = fields.iter().filter(|(k, _)| *k == key || *k == "op");
            parse::<T>(&one.map(|(k, v)| (k.clone(), v.clone())).collect()).err().as_ref() == Some(&problem)
        };
        let field =
            if problem.starts_with("missing field") { None } else { fields.keys().find(|k| *k != "op" && alone(k)) };
        plain(&problem, field)
    })
}

/// Arguments of a tool.
pub fn args<T: DeserializeOwned>(fields: &Map<String, Value>) -> Result<T, ApiError> {
    read(fields).map_err(|problem| ApiError::invalid(sentence(&problem)))
}

fn parse<T: DeserializeOwned>(fields: &Map<String, Value>) -> Result<T, String> {
    T::deserialize(fields).map_err(|e| e.to_string())
}

pub fn plain(problem: &str, field: Option<&String>) -> String {
    let quoted: Vec<&str> = problem.split('`').skip(1).step_by(2).collect();
    let (first, others) = quoted.split_first().map_or(("", &[][..]), |(a, b)| (*a, b));
    let first = short(first);
    let list = others.join(", ");
    let name = field.map_or("it".to_string(), |f| format!("\"{}\"", short(f)));
    if problem.starts_with("unknown field") {
        return match others {
            [] => format!("there is no field \"{first}\" here, and no other field either"),
            _ => format!("there is no field \"{first}\" here; the fields are {list}"),
        };
    }
    if problem.starts_with("unknown variant") {
        return format!("\"{first}\" does not fit {name}; use one of {list}");
    }
    if problem.starts_with("missing field") {
        return format!("the field \"{first}\" is missing");
    }
    if let Some((found, wanted)) = problem
        .strip_prefix("invalid type: ")
        .or_else(|| problem.strip_prefix("invalid value: "))
        .and_then(|rest| rest.split_once(", expected "))
    {
        return format!("{name} must be {}, not {}", wanted.replace("struct ", "an object like "), short(found));
    }
    if problem.starts_with("must") { format!("{name} {problem}") } else { format!("in {name}, {problem}") }
}

/// Something from outside, for an error.
pub fn short(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(80).collect()
}

pub fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    ended(&format!("{first}{}", chars.as_str()))
}

pub fn ended(text: &str) -> String {
    if text.ends_with(['.', '?']) { text.into() } else { format!("{text}.") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Default, Deserialize, PartialEq)]
    #[serde(deny_unknown_fields, default)]
    struct Sample {
        x: Option<Num>,
        count: Option<Whole>,
        on: Flag,
        ids: Many<String>,
        group: Maybe<String>,
        title: Option<String>,
    }

    fn sample(value: Value) -> Result<Sample, String> {
        read(value.as_object().unwrap())
    }

    #[test]
    fn values_written_as_text_are_understood() {
        let s = sample(json!({"x": "-4.5", "count": "7", "on": "true", "ids": "[\"a\",\"b\"]"})).unwrap();
        assert_eq!((s.x, s.count, s.on.0), (Some(Num(-4.5)), Some(Whole(7)), true));
        assert_eq!(s.ids.0, ["a", "b"]);
        assert_eq!(sample(json!({"ids": "a"})).unwrap().ids.0, ["a"]);
        assert_eq!(sample(json!({"count": 3.0})).unwrap().count, Some(Whole(3)));
    }

    #[test]
    fn a_field_set_to_null_differs_from_one_left_out() {
        assert_eq!(sample(json!({"group": null})).unwrap().group, Maybe::Null);
        assert_eq!(sample(json!({})).unwrap().group, Maybe::Missing);
        assert_eq!(sample(json!({"group": "g"})).unwrap().group, Maybe::Set("g".into()));
    }

    #[test]
    fn problems_name_the_field_and_what_fits() {
        for (value, wanted) in [
            (
                json!({"colour": "red", "x": 1}),
                "there is no field \"colour\" here; the fields are x, count, on, ids, group, title",
            ),
            (json!({"title": ["a"], "x": 1}), "\"title\" must be a string, not sequence"),
            (json!({"x": "wide", "title": "a"}), "\"x\" must be a number"),
            (json!({"x": "NaN"}), "\"x\" must be a number"),
            (json!({"count": -1}), "\"count\" must be a whole number"),
            (json!({"on": 1}), "\"on\" must be true or false"),
            (json!({"ids": [1]}), "\"ids\" must be a string, not integer `1`"),
        ] {
            assert_eq!(sample(value).unwrap_err(), wanted);
        }
    }

    #[test]
    fn sentences_start_big_and_end_with_a_stop() {
        assert_eq!(sentence("the field is missing"), "The field is missing.");
        assert_eq!(sentence("Done."), "Done.");
    }

    #[test]
    fn a_problem_does_not_repeat_a_huge_value() {
        let huge = "x".repeat(1_000_000);
        for value in [json!({&huge: 1}), json!({"title": {&huge: 1}}), json!({"group": [huge]}), json!({"x": huge})] {
            assert!(sample(value).unwrap_err().len() < 300);
        }
        let error = ApiError::invalid(huge);
        assert!(error.message.contains('…') && error.message.chars().count() < 1_400);
    }
}
