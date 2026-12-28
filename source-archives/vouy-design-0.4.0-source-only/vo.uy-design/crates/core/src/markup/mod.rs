//! Designs as text. Tags are layers, attributes are properties, and what is nested is inside.
//!
//! ```text
//! <col name="Card" w=320 p=24 gap=12 fill=$surface radius=16 border="1 $line">
//!   <text size=20 weight=700>Title</text>
//!   <text color=$muted>Some words that wrap.</text>
//!   <button>Continue</button>
//! </col>
//! ```
//!
//! [`parse`] makes a tree of tags, [`sugar`] turns tags like `button` into plain ones, [`attrs`]
//! writes attributes to a layer and shows them, [`print`] writes a layer as text, and
//! `ops/markup.rs` changes the document. What is shown equals what is read, so a layer whose
//! attributes are the same text is left alone.

pub mod attrs;
pub mod icons;
pub mod parse;
pub mod print;
pub mod sugar;
pub mod values;

pub(crate) use sugar::ink_on;

pub const MAX_SOURCE: usize = 512 * 1024;
pub const MAX_LAYERS: usize = 4000;
pub const MAX_DEPTH: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Line {line}: {message}")]
pub struct MarkupError {
    pub line: usize,
    pub message: String,
}

impl MarkupError {
    pub fn new(line: usize, message: impl Into<String>) -> Self {
        Self { line, message: message.into() }
    }
}

/// The one of `names` that `word` most likely meant.
pub fn closest<'a>(word: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let word = word.to_lowercase();
    let limit = (word.chars().count() / 3).clamp(1, 3);
    names.into_iter().map(|n| (distance(&word, &n.to_lowercase()), n)).min_by_key(|(d, _)| *d).filter(|(d, _)| *d <= limit).map(|(_, n)| n)
}

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().take(64).collect(), b.chars().take(64).collect());
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    (0..=b.len()).for_each(|j| rows[0][j] = j);
    for i in 1..=a.len() {
        rows[i][0] = i;
        for j in 1..=b.len() {
            let mut best = (rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1])).min(rows[i - 1][j] + 1).min(rows[i][j - 1] + 1);
            // Two letters the wrong way round are one mistake.
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

/// "Did you mean" for messages, with a leading space, or nothing.
pub fn hint<'a>(word: &str, names: impl IntoIterator<Item = &'a str>) -> String {
    closest(word, names).map(|n| format!(" Did you mean \"{n}\"?")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_are_near() {
        assert_eq!(closest("raduis", ["radius", "gap"]), Some("radius"));
        assert_eq!(closest("colr", ["color", "col"]), Some("color"));
        assert_eq!(closest("banana", ["radius", "gap"]), None);
    }
}
