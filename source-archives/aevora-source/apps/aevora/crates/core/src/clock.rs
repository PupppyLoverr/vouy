//! Fields that came later than the files they are in. A value that cannot be
//! read counts as not set and is written back as it was.

use jiff::civil::{Date, Time};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// How a field is written in a file.
pub trait Field: Sized {
    fn read(value: &Value) -> Option<Self>;
    fn write(&self) -> Value;
}

impl Field for Time {
    fn read(value: &Value) -> Option<Self> {
        let text = value.as_str()?;
        parse_hour(text.strip_suffix(":00").filter(|t| t.len() == 5).unwrap_or(text))
    }
    fn write(&self) -> Value {
        hour_text(*self).into()
    }
}

impl Field for Date {
    fn read(value: &Value) -> Option<Self> {
        let text = value.as_str().filter(|t| t.len() == 10)?;
        text.parse().ok()
    }
    fn write(&self) -> Value {
        self.to_string().into()
    }
}

impl Field for u32 {
    fn read(value: &Value) -> Option<Self> {
        value.as_u64()?.try_into().ok()
    }
    fn write(&self) -> Value {
        (*self).into()
    }
}

impl Field for bool {
    fn read(value: &Value) -> Option<Self> {
        value.as_bool()
    }
    fn write(&self) -> Value {
        (*self).into()
    }
}

impl Field for String {
    fn read(value: &Value) -> Option<Self> {
        value.as_str().map(str::to_string)
    }
    fn write(&self) -> Value {
        self.as_str().into()
    }
}

/// Reads "14:00", with two digits on both sides.
pub fn parse_hour(text: &str) -> Option<Time> {
    let (hour, minute) = text.split_once(':')?;
    let number = |t: &str| t.parse::<i8>().ok().filter(|_| t.len() == 2 && t.bytes().all(|b| b.is_ascii_digit()));
    Time::new(number(hour)?, number(minute)?, 0, 0).ok()
}

pub fn hour_text(time: Time) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Kept<T> {
    #[default]
    Unset,
    Set(T),
    /// What this version cannot read.
    Raw(Value),
}

impl<T> Kept<T> {
    pub fn get(&self) -> Option<&T> {
        match self {
            Kept::Set(value) => Some(value),
            _ => None,
        }
    }

    /// Replaces whatever was there, also what could not be read.
    pub fn set(&mut self, value: Option<T>) {
        *self = value.map_or(Kept::Unset, Kept::Set);
    }

    /// Takes out a value because another field changed. What could not be read
    /// stays.
    pub fn clear(&mut self) {
        if !matches!(self, Kept::Raw(_)) {
            *self = Kept::Unset;
        }
    }

    pub fn is_unset(&self) -> bool {
        matches!(self, Kept::Unset)
    }
}

impl<T: Field> Serialize for Kept<T> {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        match self {
            Kept::Unset => out.serialize_none(),
            Kept::Set(value) => value.write().serialize(out),
            Kept::Raw(value) => value.serialize(out),
        }
    }
}

impl<'de, T: Field> Deserialize<'de> for Kept<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(input)?;
        Ok(T::read(&value).map_or(Kept::Raw(value), Kept::Set))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn there_and_back<T: Field>(value: Value) -> (bool, Value) {
        let kept: Kept<T> = serde_json::from_value(value).unwrap();
        (kept.get().is_some(), serde_json::to_value(&kept).unwrap())
    }

    #[test]
    fn hours_are_read_with_and_without_seconds() {
        for text in ["14:00", "14:00:00"] {
            assert_eq!(there_and_back::<Time>(json!(text)), (true, json!("14:00")), "{text}");
        }
        for text in ["25:00", "24:00", "9:30", "14:60", "14:00:30", "+1:00", "14", "", "14:00:00:00"] {
            assert_eq!(there_and_back::<Time>(json!(text)), (false, json!(text)), "{text}");
        }
    }

    #[test]
    fn what_cannot_be_read_stays_as_it_was() {
        for value in [json!(-3), json!("long"), json!(4.5), json!([1, {"a": null}]), json!(null)] {
            assert_eq!(there_and_back::<u32>(value.clone()), (false, value));
        }
        assert_eq!(there_and_back::<bool>(json!("yes")), (false, json!("yes")));
        assert_eq!(there_and_back::<Date>(json!("soon")), (false, json!("soon")));
        assert_eq!(there_and_back::<Date>(json!("2026-11-18")), (true, json!("2026-11-18")));
        let mut kept: Kept<u32> = Kept::Raw(json!("long"));
        kept.clear();
        assert_eq!(kept, Kept::Raw(json!("long")));
        kept.set(None);
        assert!(kept.is_unset());
    }
}
