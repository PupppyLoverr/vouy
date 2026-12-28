use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::sync::Arc;

/// A stable identifier: a short prefix, the creation time and random bits.
///
/// Ids are used as file names, so `parse` only accepts characters that are safe
/// in a path on every system.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(Arc<str>);

const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
pub const MAX_ID_LEN: usize = 64;

impl Id {
    pub fn new(prefix: &str) -> Self {
        let millis =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).expect("the system random source is available");
        let mut text = String::with_capacity(prefix.len() + 21);
        text.push_str(prefix);
        text.push('_');
        push_base32(&mut text, millis, 9);
        push_base32(&mut text, u64::from_le_bytes(random), 11);
        Self(text.into())
    }

    pub fn parse(text: &str) -> Option<Self> {
        let ok = !text.is_empty()
            && text.len() <= MAX_ID_LEN
            && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        ok.then(|| Self(text.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn push_base32(out: &mut String, value: u64, digits: u32) {
    for i in (0..digits).rev() {
        out.push(ALPHABET[((value >> (i * 5)) & 31) as usize] as char);
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::borrow::Borrow<str> for Id {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl Serialize for Id {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Id::parse(&text).ok_or_else(|| serde::de::Error::custom("not a valid id"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_safe_in_paths() {
        let ids: std::collections::HashSet<_> = (0..10_000).map(|_| Id::new("n")).collect();
        assert_eq!(ids.len(), 10_000);
        assert!(ids.iter().all(|id| Id::parse(id.as_str()).as_ref() == Some(id)));
    }

    #[test]
    fn rejects_text_that_could_escape_a_folder() {
        for bad in ["", "..", "../x", "a/b", "a\\b", "a b", "é", "a.b", &"x".repeat(65)] {
            assert!(Id::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn invalid_ids_fail_to_deserialize() {
        assert!(serde_json::from_str::<Id>("\"../../etc\"").is_err());
        assert_eq!(serde_json::from_str::<Id>("\"n_1\"").unwrap().as_str(), "n_1");
    }
}
