//! The record of a person's yes to a copy of their voice or face. Only the person at the window makes one, through
//! `Editor::set_consents`. No command can carry it.
//!
//! The copy in a film only shows what was allowed. It opens nothing, because anybody can write a project file: a request is
//! checked against the list on this computer.

use crate::model::Id;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Consent {
    /// Its number in the list of the computer that recorded it. Not an id of the film.
    pub id: Id,
    /// Whose voice or face it is.
    pub person: String,
    /// The day, as 2026-12-24.
    pub given: String,
    pub purpose: String,
    /// Such as en. Empty means any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    /// The last day it holds, as 2027-12-24. None means until it is withdrawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// The spoken yes, on the computer that recorded it.
    pub recording: PathBuf,
    /// Finger print of that recording.
    pub recording_print: String,
    /// The day it was withdrawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub withdrawn: Option<String>,
}

impl Consent {
    /// Whether it holds on a day, given as 2026-12-24.
    pub fn holds_on(&self, day: &str) -> bool {
        self.withdrawn.is_none() && !self.given.is_empty() && self.given.as_str() <= day && self.until.as_deref().is_none_or(|u| day <= u)
    }

    /// Whether it covers a language, such as en or en-GB.
    pub fn covers(&self, language: &str) -> bool {
        let short = |l: &str| l.split(['-', '_']).next().unwrap_or("").to_lowercase();
        self.languages.is_empty() || self.languages.iter().any(|l| short(l) == short(language))
    }
}
