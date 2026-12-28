//! What a person typed, as a list of things to look for.

use super::index::Vocabulary;
use super::looks::{EMPTY, Look, NAMES};
use super::text;

/// Letters of a query that are read, and things that it can ask for. More than anyone types, and it keeps the work for one
/// search small.
const LETTERS: usize = 300;
const WANTS: usize = 24;

/// One thing the query asks for.
pub(super) struct Want {
    /// Words in the order they must be said, each with the words of the project that agree with it and how well.
    pub words: Vec<Vec<(u32, f32)>>,
    /// As it was typed.
    pub shown: String,
    /// The words were in quotes, so they must be said, one right after the other.
    pub exact: bool,
    /// The words must stand next to each other, as letters do in scripts without spaces.
    pub tight: bool,
    pub look: Option<Look>,
    /// How much it counts. Rare words say more than frequent ones.
    pub weight: f32,
}

pub(super) struct Ask {
    pub wants: Vec<Want>,
    /// Every word as it was typed, also the small ones, for telling a sentence that was typed as it was said.
    pub typed: Vec<Option<u32>>,
}

struct Token<'a> {
    text: &'a str,
    low: String,
    /// The word is not finished yet.
    open: bool,
    /// Follows the one before without a space, in a script that has none.
    joined: bool,
}

fn tokens<'a>(part: &'a str, last: bool) -> Vec<Token<'a>> {
    let at = |w: &str| w.as_ptr() as usize - part.as_ptr() as usize;
    let mut out: Vec<Token> = vec![];
    let mut end = usize::MAX;
    for w in text::split(part) {
        let from = at(w);
        let joined = from == end && w.starts_with(text::unspaced);
        end = if w.starts_with(text::unspaced) { from + w.len() } else { usize::MAX };
        out.push(Token { text: w, low: w.to_lowercase(), open: last && from + w.len() == part.len(), joined });
    }
    out
}

impl Ask {
    pub fn read(query: &str, words: &Vocabulary) -> Ask {
        let query = query.char_indices().nth(LETTERS).map_or(query, |(end, _)| &query[..end]);
        let mut wants = vec![];
        let mut typed = vec![];
        let parts: Vec<&str> = query.split(['"', '“', '”', '„', '«', '»']).collect();
        for (i, part) in parts.iter().enumerate() {
            let list = tokens(part, i + 1 == parts.len());
            typed.extend(list.iter().map(|t| words.id(&text::stem(t.text))));
            // A quote that is still open is still being typed, so it is not strict yet.
            if i % 2 == 1 && i + 1 < parts.len() {
                if !list.is_empty() {
                    let own = list.iter().map(|t| exactly(words, t.text)).collect();
                    wants.push(Want { words: own, shown: part.trim().to_owned(), exact: true, tight: true, look: None, weight: 1.0 });
                }
                continue;
            }
            loose(&list, words, true, &mut wants);
        }
        // A query of small words only, such as "where is it", is still a query.
        if wants.is_empty() {
            for part in &parts {
                loose(&tokens(part, false), words, false, &mut wants);
            }
        }
        wants.truncate(WANTS);
        Ask { wants, typed }
    }
}

fn exactly(words: &Vocabulary, text: &str) -> Vec<(u32, f32)> {
    let mut like = words.like(&text::stem(text), false);
    like.retain(|l| l.1 >= 0.7);
    like
}

fn loose(list: &[Token], words: &Vocabulary, skip: bool, wants: &mut Vec<Want>) {
    let mut k = 0;
    while k < list.len() && wants.len() < WANTS {
        let named = NAMES.iter().find_map(|(name, look)| {
            let n = name.split(' ').count();
            let fits = list.len() >= k + n && name.split(' ').zip(&list[k..]).all(|(a, b)| a == b.low);
            (fits && skip).then_some((n, *look))
        });
        let mut n = named.map_or(1, |f| f.0);
        while named.is_none() && list.get(k + n).is_some_and(|t| t.joined) {
            n += 1;
        }
        let own = &list[k..k + n];
        k += n;
        if skip && named.is_none() && EMPTY.contains(&own[0].low.as_str()) && !(own[0].open && list.len() == 1) {
            continue;
        }
        let tight = own.len() > 1 && named.is_none();
        let stems: Vec<String> = own.iter().map(|t| text::stem(t.text)).collect();
        let like = stems.iter().zip(own).map(|(s, t)| words.like(s, t.open)).collect();
        let look = named.map(|f| f.1).or_else(|| if skip && own.len() == 1 && words.id(&stems[0]).is_none() { guess(&own[0]) } else { None });
        // The words between the first and the last, as they were typed.
        let shown = own.iter().map(|t| t.text).collect::<Vec<_>>().join(if tight { "" } else { " " });
        wants.push(Want { words: like, shown, exact: false, tight, look, weight: 1.0 });
    }
}

/// The look someone means with a word that has a small fault or is not finished.
fn guess(t: &Token) -> Option<Look> {
    let single = || NAMES.iter().filter(|n| !n.0.contains(' '));
    if t.open && t.low.chars().count() >= 3 {
        let begins: Vec<Look> = single().filter(|n| n.0.starts_with(&t.low)).map(|n| n.1).collect();
        if begins.first().is_some_and(|f| begins.iter().all(|b| b == f)) {
            return begins.first().copied();
        }
    }
    single().map(|n| (text::misspelt(&t.low, n.0), n.1)).filter(|m| m.0 > 0.0).max_by(|a, b| a.0.total_cmp(&b.0)).map(|m| m.1)
}
