//! Design tokens: the variables and styles of a file as text for code, and back again.
//!
//! `json` has the format of the Design Tokens Community Group and that of Tokens Studio, `css` custom
//! properties and the theme block of Tailwind, and `describe` the page for coding agents. What is read
//! becomes [`Tokens`], which `Editor::compare_tokens` and `Editor::import_tokens` match by name.

mod css;
mod describe;
mod json;

use std::collections::HashMap;

use vds_doc::{Document, Style, StyleProperty, Variable, VariableKind, VariableValue};
use vds_export::css_variable_reference;

pub(crate) use css::suits;
pub(crate) use json::style_value;

pub const MAX_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_TOKENS: usize = 10_000;
/// How deep groups and blocks can be nested.
pub const MAX_DEPTH: usize = 32;
const MAX_NOTES: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// The JSON format of the Design Tokens Community Group.
    Json,
    /// CSS custom properties with a selector for each mode.
    Css,
    /// A theme block for Tailwind 4.
    Tailwind,
    /// A page that describes the design system.
    DesignMd,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Json, Format::Css, Format::Tailwind, Format::DesignMd];
    pub const NAMES: [&'static str; 4] = ["json", "css", "tailwind", "design_md"];

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().zip(Self::NAMES).find(|(_, n)| *n == name).map(|(f, _)| f)
    }

    /// The format a file name asks for.
    pub fn of_file(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        match name.rsplit_once('.')?.1 {
            "json" => Some(Format::Json),
            "css" => Some(Format::Css),
            "md" => Some(Format::DesignMd),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Json => "Design tokens (JSON)",
            Format::Css => "CSS custom properties",
            Format::Tailwind => "Tailwind 4 theme",
            Format::DesignMd => "DESIGN.md",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Json => "json",
            Format::Css | Format::Tailwind => "css",
            Format::DesignMd => "md",
        }
    }

    /// The usual name of the file.
    pub fn file_name(self) -> &'static str {
        match self {
            Format::Json => "design.tokens.json",
            Format::Css => "tokens.css",
            Format::Tailwind => "theme.css",
            Format::DesignMd => "DESIGN.md",
        }
    }
}

/// Text for a file, and what could not be put into it.
#[derive(Clone, Debug, PartialEq)]
pub struct Exported {
    pub text: String,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("The file has no variables, styles or components.")]
    Nothing,
    #[error("There is nothing to import in this file.")]
    NoTokens,
    #[error("A file of tokens can be at most {} MB.", MAX_BYTES / (1024 * 1024))]
    TooLarge,
    #[error("A file can have at most {MAX_TOKENS} tokens.")]
    TooMany,
    #[error("This file is nested more than {MAX_DEPTH} levels deep.")]
    TooDeep,
    #[error("These tokens follow each other in a circle: {0}.")]
    Circle(String),
    #[error("This cannot be read as tokens. {0}")]
    Broken(String),
}

pub fn export(doc: &Document, format: Format) -> Result<Exported, TokenError> {
    let components = format == Format::DesignMd && doc.nodes.values().any(|n| matches!(n.kind, vds_doc::NodeKind::Component(_)));
    if doc.variables.is_empty() && doc.styles.is_empty() && !components {
        return Err(TokenError::Nothing);
    }
    let mut notes = Notes::default();
    let text = match format {
        Format::Json => json::export(doc, &mut notes),
        Format::Css => css::export(doc, false, &mut notes),
        Format::Tailwind => css::export(doc, true, &mut notes),
        Format::DesignMd => describe::export(doc),
    };
    Ok(Exported { text, notes: notes.done() })
}

/// What a file of tokens holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tokens {
    pub(crate) sets: Vec<Set>,
    pub(crate) styles: Vec<StyleToken>,
    /// What was left out, in full sentences.
    pub notes: Vec<String>,
    /// Names come from CSS, so they are matched by the name a variable has there.
    pub(crate) css: bool,
}

/// The tokens of one collection.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Set {
    /// The collection, or `None` when the file does not say.
    pub name: Option<String>,
    /// Names of the modes. `None` is the default mode, whatever it is called.
    pub modes: Vec<Option<String>>,
    pub default: usize,
    pub tokens: Vec<Token>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Token {
    pub name: String,
    pub kind: VariableKind,
    /// One for each mode of the set. `None` where the file says nothing.
    pub values: Vec<Option<Given>>,
    pub description: Option<String>,
    pub scopes: Option<Vec<String>>,
    /// Every value was understood. In CSS a mode without one then has the usual value.
    pub whole: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Given {
    Value(VariableValue),
    /// Another token of the file: its set and its place there.
    Token(usize, usize),
    /// A name that is not in the file. The document may have it.
    Outside(String),
}

#[derive(Clone, Debug)]
pub(crate) struct StyleToken {
    pub name: String,
    pub property: StyleProperty,
    pub style: Style,
    pub description: Option<String>,
}

impl PartialEq for StyleToken {
    fn eq(&self, o: &Self) -> bool {
        self.name == o.name && self.property == o.property && self.description == o.description && style_value(&self.style) == style_value(&o.style)
    }
}

/// Reads tokens. JSON begins with a brace, everything else is taken for CSS.
pub fn read(bytes: &[u8]) -> Result<Tokens, TokenError> {
    if bytes.len() > MAX_BYTES {
        return Err(TokenError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| TokenError::Broken("It is not a text file.".into()))?;
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let tokens = if text.starts_with(['{', '[']) { json::read(text)? } else { css::read(text)? };
    if tokens.sets.iter().all(|s| s.tokens.is_empty()) && tokens.styles.is_empty() {
        return Err(match tokens.notes.first() {
            Some(note) => TokenError::Broken(note.clone()),
            None => TokenError::NoTokens,
        });
    }
    Ok(tokens)
}

/// Sentences for people, of which only the first ones are kept.
#[derive(Default)]
pub(crate) struct Notes {
    list: Vec<String>,
    more: usize,
}

impl Notes {
    pub fn add(&mut self, note: impl Into<String>) {
        if self.list.len() < MAX_NOTES { self.list.push(note.into()) } else { self.more += 1 }
    }

    pub fn done(mut self) -> Vec<String> {
        if self.more > 0 {
            self.list.push(format!("And {} more.", self.more));
        }
        self.list
    }
}

/// A name or value from a file, short enough for a message.
pub(crate) fn brief(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(60) {
        Some((end, _)) => format!("{}...", &line[..end]),
        None => line,
    }
}

/// The names a variable can have in CSS, the usual one first.
pub(crate) fn css_names(doc: &Document) -> HashMap<String, String> {
    let theme = css::theme_names(doc);
    let mut out: HashMap<String, String> = HashMap::new();
    let all: Vec<&Variable> = crate::ops::collections(doc).into_iter().flat_map(|c| c.variables.iter().filter_map(|id| doc.variables.get(id))).collect();
    let passes: [&dyn Fn(&Variable) -> String; 3] =
        [&|v| property(v), &|v| theme.get(v.id.as_str()).cloned().unwrap_or_else(|| property(v)), &|v| format!("--{}", v.name.replace(['/', ' '], "-"))];
    for name in passes {
        for v in &all {
            out.entry(name(v)).or_insert_with(|| v.id.clone());
        }
    }
    out
}

/// The custom property of a variable, such as `--brand-accent`.
pub(crate) fn property(v: &Variable) -> String {
    css_variable_reference(v).trim_start_matches("var(").trim_end_matches(')').into()
}

#[cfg(test)]
mod tests;
