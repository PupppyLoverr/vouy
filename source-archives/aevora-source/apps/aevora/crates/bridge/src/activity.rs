use crate::grants::agents_dir;
use crate::lines;
use crate::ops::cut;
use core_model::Id;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const KEEP: usize = 1000;
const SLACK: usize = 250;
/// A file below this size cannot hold more than `KEEP` entries.
const SMALL: u64 = 96 * 1024;
const REPEAT_SECONDS: i64 = 600;
const SUMMARY_CHARS: usize = 400;

/// One thing an agent did or tried, for the person to read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub at: Timestamp,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<Id>,
    pub tool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<Id>,
    /// What happened, in plain words.
    pub summary: String,
    pub ok: bool,
    /// The step on the canvas, which `Board::revert` can take back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx: Option<Id>,
}

fn path(workspace: &Path) -> PathBuf {
    agents_dir(workspace).join("activity.jsonl")
}

pub fn newest(workspace: &Path) -> Option<Activity> {
    lines::last(&path(workspace))
}

/// The newest entries, the latest first.
pub fn recent(workspace: &Path, limit: usize) -> Vec<Activity> {
    let mut all: Vec<Activity> = lines::read(&path(workspace));
    all.reverse();
    all.truncate(limit);
    all
}

/// A failure to log never stops the work itself.
pub(crate) fn add(workspace: &Path, entry: &Activity) {
    let path = path(workspace);
    if lines::append(&path, &short(entry)).is_ok() && std::fs::metadata(&path).is_ok_and(|m| m.len() > SMALL) {
        let all: Vec<Activity> = lines::read(&path);
        if all.len() > KEEP + SLACK {
            let _ = lines::replace(&path, &all[all.len() - KEEP..]);
        }
    }
}

/// Logs reading and refused calls, but the same thing only once in ten minutes.
pub(crate) fn add_once(workspace: &Path, entry: &Activity) {
    let entry = &short(entry);
    let same = |a: &Activity| {
        (&a.grant, &a.tool, &a.canvas, &a.summary) == (&entry.grant, &entry.tool, &entry.canvas, &entry.summary)
            && entry.at.as_second() - a.at.as_second() < REPEAT_SECONDS
    };
    if !recent(workspace, 50).iter().any(same) {
        add(workspace, entry);
    }
}

fn short(entry: &Activity) -> Activity {
    Activity { summary: cut(&entry.summary, SUMMARY_CHARS), ..entry.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::scratch;

    fn entry(summary: &str, at: i64) -> Activity {
        Activity {
            at: Timestamp::from_second(at).unwrap(),
            agent: "Vouy".into(),
            grant: Id::parse("g_1"),
            tool: "get_canvas".into(),
            canvas: None,
            summary: summary.into(),
            ok: true,
            tx: None,
        }
    }

    #[test]
    fn the_newest_thousand_are_kept() {
        let root = scratch("activity");
        let all: Vec<Activity> = (0..KEEP + SLACK).map(|n| entry(&format!("Step {n}"), n as i64)).collect();
        lines::replace(&path(&root), &all).unwrap();
        add(&root, &entry("Newest", 9_999));
        let kept = recent(&root, usize::MAX);
        assert_eq!((kept.len(), kept[0].summary.as_str()), (KEEP, "Newest"));
        add(&root, &entry("After", 10_000));
        assert_eq!(recent(&root, usize::MAX).len(), KEEP + 1);
        assert_eq!(recent(&root, 2).len(), 2);
        assert_eq!(newest(&root).unwrap().summary, "After");
    }

    #[test]
    fn reading_again_and_again_is_one_entry() {
        let root = scratch("activity-once");
        for at in [100, 200, 300, 900] {
            add_once(&root, &entry("Read the canvas", at));
        }
        assert_eq!(recent(&root, 9).iter().map(|a| a.at.as_second()).collect::<Vec<_>>(), [900, 100]);
    }
}
