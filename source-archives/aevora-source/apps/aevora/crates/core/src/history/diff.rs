//! What changed between two texts, by lines first and by words inside of them.

use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Same,
    Added,
    Removed,
}

/// The pieces that are not `Removed` make up the new text, and those that are
/// not `Added` the old one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
    pub change: Change,
    pub text: &'a str,
}

/// With more changed words than this only whole lines are compared.
const MAX_WORDS: usize = 5000;
/// With more differences than this the middle counts as all new.
const MAX_STEPS: usize = 2000;

pub fn diff<'a>(before: &'a str, after: &'a str) -> Vec<Piece<'a>> {
    let blocks = blocks(&Parts::lines(before), &Parts::lines(after));
    let words = |b: &Block<'a>| [b.old, b.new].map(|text| Parts::words(if b.same { "" } else { text }));
    let split: Vec<_> = blocks.iter().map(words).collect();
    let by_words = split.iter().flatten().map(Parts::len).sum::<usize>() <= MAX_WORDS;
    let mut out = Vec::new();
    for (block, [old, new]) in blocks.iter().zip(&split) {
        if block.same || !by_words || block.old.is_empty() || block.new.is_empty() {
            block.add_to(&mut out);
        } else {
            self::blocks(old, new).iter().for_each(|b| b.add_to(&mut out));
        }
    }
    out
}

/// How many words were added, or taken out when that is more.
pub fn changed_words(before: &str, after: &str) -> usize {
    let (mut added, mut removed) = (0, 0);
    for piece in diff(before, after) {
        match piece.change {
            Change::Same => {}
            Change::Added => added += crate::markdown::word_count(piece.text),
            Change::Removed => removed += crate::markdown::word_count(piece.text),
        }
    }
    added.max(removed)
}

/// A text cut into parts, by where each begins and the last one ends.
struct Parts<'a> {
    text: &'a str,
    cuts: Vec<usize>,
}

impl<'a> Parts<'a> {
    fn lines(text: &'a str) -> Self {
        let ends = text.split_inclusive('\n').scan(0, |at, line| {
            *at += line.len();
            Some(*at)
        });
        Self { text, cuts: std::iter::once(0).chain(ends).collect() }
    }

    /// Words, and every other character on its own, each with the spaces before it.
    fn words(text: &'a str) -> Self {
        let mut cuts = vec![0];
        let mut before = None;
        for (at, c) in text.char_indices() {
            let goes_on = |b: char| b == ' ' || (b.is_alphanumeric() && c.is_alphanumeric());
            if before.is_some_and(|b| !goes_on(b)) {
                cuts.push(at);
            }
            before = Some(c);
        }
        if !text.is_empty() {
            cuts.push(text.len());
        }
        Self { text, cuts }
    }

    fn len(&self) -> usize {
        self.cuts.len() - 1
    }

    fn get(&self, parts: Range<usize>) -> &'a str {
        &self.text[self.cuts[parts.start]..self.cuts[parts.end]]
    }
}

/// A part of both texts that is the same, or that was replaced.
struct Block<'a> {
    same: bool,
    old: &'a str,
    new: &'a str,
}

impl<'a> Block<'a> {
    fn add_to(&self, out: &mut Vec<Piece<'a>>) {
        let pieces = if self.same {
            [(Change::Same, self.new), (Change::Same, "")]
        } else {
            [(Change::Removed, self.old), (Change::Added, self.new)]
        };
        for (change, text) in pieces.into_iter().filter(|(_, text)| !text.is_empty()) {
            out.push(Piece { change, text });
        }
    }
}

fn blocks<'a>(old: &Parts<'a>, new: &Parts<'a>) -> Vec<Block<'a>> {
    let mut names: HashMap<&str, u32> = HashMap::new();
    let mut numbers = |parts: &Parts<'a>| -> Vec<u32> {
        let mut number = |at| {
            let next = names.len() as u32;
            *names.entry(parts.get(at..at + 1)).or_insert(next)
        };
        (0..parts.len()).map(&mut number).collect()
    };
    let (a, b) = (numbers(old), numbers(new));
    let (mut out, mut x, mut y) = (Vec::new(), 0, 0);
    for (from, to, count) in common(&a, &b).into_iter().chain([(a.len(), b.len(), 0)]) {
        if from > x || to > y {
            out.push(Block { same: false, old: old.get(x..from), new: new.get(y..to) });
        }
        (x, y) = (from + count, to + count);
        if count > 0 {
            out.push(Block { same: true, old: old.get(from..x), new: new.get(to..y) });
        }
    }
    out
}

/// The longest common subsequence as runs: where each begins in both, and how
/// long it is. This is the way of Myers, "An O(ND) difference algorithm".
fn common(a: &[u32], b: &[u32]) -> Vec<(usize, usize, usize)> {
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (rest_a, rest_b) = (&a[start..], &b[start..]);
    let end = rest_a.iter().rev().zip(rest_b.iter().rev()).take_while(|(x, y)| x == y).count();
    let (n, m) = (rest_a.len() - end, rest_b.len() - end);
    let mut out = vec![(0, 0, start)];
    out.extend(steps(&rest_a[..n], &rest_b[..m]).into_iter().map(|(x, y, count)| (start + x, start + y, count)));
    out.push((start + n, start + m, end));
    out.retain(|run| run.2 > 0);
    out
}

fn steps(a: &[u32], b: &[u32]) -> Vec<(usize, usize, usize)> {
    let (n, m) = (a.len() as i32, b.len() as i32);
    if n == 0 || m == 0 {
        return Vec::new();
    }
    let most = (n + m).min(MAX_STEPS as i32);
    // How far each diagonal got, and the same before each step.
    let mut far = vec![0i32; 2 * most as usize + 3];
    let at = |k: i32| (k + most + 1) as usize;
    let mut trace: Vec<Vec<i32>> = Vec::new();
    let from = |far: &dyn Fn(i32) -> i32, k: i32, d: i32| {
        let down = k == -d || (k != d && far(k - 1) < far(k + 1));
        if down { (k + 1, far(k + 1)) } else { (k - 1, far(k - 1) + 1) }
    };
    let mut found = None;
    'search: for d in 0..=most {
        trace.push(far[at(-d - 1)..=at(d + 1)].to_vec());
        for k in (-d..=d).step_by(2) {
            let mut x = if d == 0 { 0 } else { from(&|k| far[at(k)], k, d).1 };
            while x < n && x - k < m && a[x as usize] == b[(x - k) as usize] {
                x += 1;
            }
            far[at(k)] = x;
            if x >= n && x - k >= m {
                found = Some(d);
                break 'search;
            }
        }
    }
    let Some(last) = found else { return Vec::new() };
    let (mut out, mut x, mut k) = (Vec::new(), n, n - m);
    for d in (0..=last).rev() {
        let before = &trace[d as usize];
        let (next, entered) = if d == 0 { (0, 0) } else { from(&|k| before[(k + d + 1) as usize], k, d) };
        out.push((entered as usize, (entered - k) as usize, (x - entered) as usize));
        x = if d == 0 { 0 } else { before[(next + d + 1) as usize] };
        k = next;
    }
    out.reverse();
    out.retain(|run| run.2 > 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Change::{Added, Removed, Same};

    fn read<'a>(before: &'a str, after: &'a str) -> Vec<(Change, &'a str)> {
        diff(before, after).into_iter().map(|p| (p.change, p.text)).collect()
    }

    fn check(before: &str, after: &str) {
        let pieces = diff(before, after);
        let text = |without| pieces.iter().filter(|p| p.change != without).map(|p| p.text).collect::<String>();
        assert_eq!((text(Added).as_str(), text(Removed).as_str()), (before, after));
    }

    #[test]
    fn a_word_that_was_replaced_is_found_in_its_line() {
        let before = "One\nThe plate is the most difficult one.\nThree\n";
        let after = "One\nThe plate is the largest one.\nThree\nFour\n";
        assert_eq!(
            read(before, after),
            [
                (Same, "One\n"),
                (Same, "The plate is the"),
                (Removed, " most difficult"),
                (Added, " largest"),
                (Same, " one.\n"),
                (Same, "Three\n"),
                (Added, "Four\n"),
            ]
        );
        assert_eq!(changed_words(before, after), 2);
        assert_eq!((read("", ""), changed_words("a b", "")), (vec![], 2));
    }

    #[test]
    fn the_pieces_make_up_both_texts() {
        let mut seed = 7u64;
        let mut random = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % below
        };
        let words = ["a", "b ", "c  ", "\n", "\n", "\u{e9}t\u{e9} ", ", ", "  ", "\u{1f331}"];
        for _ in 0..400 {
            let [before, after] = [(); 2].map(|()| {
                let length = random(30);
                (0..length).map(|_| words[random(words.len() as u64) as usize]).collect::<String>()
            });
            check(&before, &after);
        }
    }

    #[test]
    fn it_finds_as_much_in_common_as_there_is() {
        let numbers = |text: &str| text.bytes().map(u32::from).collect::<Vec<_>>();
        for (a, b, wanted) in [("abcabba", "cbabac", 4), ("abc", "abc", 3), ("abc", "xyz", 0), ("xaxbxc", "abc", 3)] {
            let runs = common(&numbers(a), &numbers(b));
            assert_eq!(runs.iter().map(|r| r.2).sum::<usize>(), wanted, "{a} {b}");
        }
    }

    #[test]
    fn two_long_texts_without_anything_in_common_take_no_time() {
        let many = |word: &str| (0..20_000).map(|n| format!("{word} {n}{word}\n")).collect::<String>();
        let (before, after) = (many("old"), many("new"));
        let started = std::time::Instant::now();
        check(&before, &after);
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
        assert_eq!(diff(&before, &after).len(), 2);
    }
}
