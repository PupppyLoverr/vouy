//! Puts lists together that two people sorted and added to.

use std::collections::{BTreeMap, BTreeSet};

use super::Side;

/// The entries of `keep` in an order that has the changes of both sides. Says whether both sorted
/// the same entries in different ways, in which case `side` counts.
pub(super) fn order<T: Ord + Clone>(base: &[T], ours: &[T], theirs: &[T], keep: &BTreeSet<T>, side: Side) -> (Vec<T>, bool) {
    let (in_base, in_ours, in_theirs): (BTreeSet<&T>, BTreeSet<&T>, BTreeSet<&T>) = (base.iter().collect(), ours.iter().collect(), theirs.iter().collect());
    let common = |list: &[T]| -> Vec<T> {
        list.iter().filter(|k| keep.contains(k) && in_base.contains(k) && in_ours.contains(k) && in_theirs.contains(k)).cloned().collect()
    };
    let (b, o, t) = (common(base), common(ours), common(theirs));
    let clash = o != b && t != b && o != t;
    let main = if clash {
        if side == Side::Ours { o } else { t }
    } else if o != b {
        o
    } else {
        t
    };
    // What only one side has follows the entry before it.
    let fixed: BTreeSet<&T> = main.iter().collect();
    let mut placed: BTreeSet<&T> = BTreeSet::new();
    let mut groups: BTreeMap<Option<&T>, Vec<Vec<T>>> = BTreeMap::new();
    for list in [ours, theirs] {
        let mut after = None;
        let mut own: BTreeMap<Option<&T>, Vec<T>> = BTreeMap::new();
        for k in list.iter().filter(|k| keep.contains(k)) {
            if fixed.contains(k) {
                after = Some(k);
            } else if placed.insert(k) {
                own.entry(after).or_default().push(k.clone());
            }
        }
        for (after, group) in own {
            groups.entry(after).or_default().push(group);
        }
    }
    let mut out = Vec::with_capacity(keep.len());
    for after in std::iter::once(None).chain(main.iter().map(Some)) {
        out.extend(after.cloned());
        let mut here = groups.remove(&after).unwrap_or_default();
        here.sort_by(|a, b| a.iter().min().cmp(&b.iter().min()));
        out.extend(here.into_iter().flatten());
    }
    let have: BTreeSet<T> = out.iter().cloned().collect();
    out.extend(keep.iter().filter(|k| !have.contains(k)).cloned());
    (out, clash)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(b: &[u8], o: &[u8], t: &[u8], keep: &[u8]) -> (Vec<u8>, bool) {
        order(b, o, t, &keep.iter().copied().collect(), Side::Ours)
    }

    #[test]
    fn both_sides_add_and_sort() {
        assert_eq!(run(&[1, 2, 3], &[1, 2, 3, 4], &[1, 2, 3, 5], &[1, 2, 3, 4, 5]), (vec![1, 2, 3, 4, 5], false));
        assert_eq!(run(&[1, 2, 3], &[3, 1, 2], &[1, 9, 2, 3], &[1, 2, 3, 9]), (vec![3, 1, 9, 2], false));
        assert_eq!(run(&[1, 2, 3], &[3, 1, 2], &[2, 1, 3], &[1, 2, 3]), (vec![3, 1, 2], true));
        assert_eq!(run(&[1, 2], &[2], &[1, 2, 7], &[2, 7, 8]), (vec![2, 7, 8], false));
    }
}
