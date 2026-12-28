use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    Invalid,
    NotFound,
    Conflict,
    Busy,
    Forbidden,
    ApprovalRequired,
    Declined,
    Unauthorized,
    UnsupportedVersion,
    Unavailable,
    TooLarge,
}

/// A message can repeat what an agent wrote, which has no limit of its own.
const START: usize = 1000;
const END: usize = 300;

/// Why a call failed, in one sentence. Nothing was changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: Code,
    pub message: String,
    /// The place of the failed operation in its batch, counted from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<usize>,
    /// What helps to go on, such as `current` after a conflict.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl ApiError {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self { code, message: without_middle(message.into()), operation: None, more: Map::new() }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(Code::Invalid, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(Code::NotFound, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(Code::Forbidden, message)
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(Code::Unavailable, message)
    }

    pub fn with(mut self, key: &str, value: Value) -> Self {
        self.more.insert(key.into(), value);
        self
    }

    pub fn at(mut self, operation: usize) -> Self {
        self.operation = Some(operation);
        self
    }
}

fn without_middle(text: String) -> String {
    let Some((to, _)) = text.char_indices().nth(START) else { return text };
    let from = text.char_indices().rev().nth(END - 1).map_or(0, |(at, _)| at);
    if from <= to { text } else { format!("{} … {}", &text[..to], &text[from..]) }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}
