//! First answers to calls that carry a `request_id`, so that a repeated call
//! does its work once, even when the first answer got lost in a crash.

use crate::grants::{agents_dir, hash};
use crate::lines;
use core_model::{Id, Ref, Workspace};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

/// For each agent.
const KEEP: usize = 200;
const SLACK: usize = 50;

/// How to tell that the work behind an answer really reached the disk. The
/// answer is written first and the work right after it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Proof {
    /// A canvas and the least `seq` it has with the change in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<(Id, u64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Ref>,
}

impl Proof {
    fn holds(&self, ws: &mut Workspace) -> bool {
        let trashed = |ws: &Workspace, id: &Id| ws.trash.entries().iter().any(|e| e.item == *id);
        let canvas = self.canvas.as_ref().is_none_or(|(id, seq)| {
            trashed(ws, id) || ws.boards.open(id, &mut ws.notices).is_ok_and(|board| board.seq() >= *seq)
        });
        canvas && self.items.iter().all(|what| trashed(ws, &what.id) || ws.title_of(what).is_some())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Stored {
    grant: Id,
    request: String,
    /// Hash of the tool and its arguments.
    call: String,
    reply: Value,
    proof: Proof,
}

pub enum Found {
    Reply(Value),
    /// The same key came with another call.
    Mismatch,
    Nothing,
}

fn path(ws: &Workspace) -> PathBuf {
    agents_dir(ws.root()).join("replies.jsonl")
}

pub fn call_hash(tool: &str, args: &Value) -> String {
    hash(&format!("{tool}\n{args}"))
}

pub fn find(ws: &mut Workspace, grant: &Id, request: &str, call: &str) -> Found {
    let all: Vec<Stored> = lines::read(&path(ws));
    let Some(stored) = all.into_iter().rev().find(|s| s.grant == *grant && s.request == request) else {
        return Found::Nothing;
    };
    if stored.call != call {
        Found::Mismatch
    } else if stored.proof.holds(ws) {
        Found::Reply(stored.reply)
    } else {
        Found::Nothing
    }
}

pub fn keep(
    ws: &Workspace,
    grant: &Id,
    request: &str,
    call: String,
    reply: &Value,
    proof: Proof,
) -> std::io::Result<()> {
    let path = path(ws);
    let stored = Stored { grant: grant.clone(), request: request.into(), call, reply: reply.clone(), proof };
    lines::append(&path, &stored)?;
    let mut all: Vec<Stored> = lines::read(&path);
    let mut counts: HashMap<Id, usize> = HashMap::new();
    for stored in &all {
        *counts.entry(stored.grant.clone()).or_default() += 1;
    }
    if counts.values().any(|n| *n > KEEP + SLACK) {
        all.retain(|s| {
            let left = counts.get_mut(&s.grant).map_or(0, |n| std::mem::replace(n, n.saturating_sub(1)));
            left <= KEEP
        });
        lines::replace(&path, &all)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{open, scratch};
    use core_model::canvas::Info;
    use serde_json::json;

    fn id(text: &str) -> Id {
        Id::parse(text).unwrap()
    }

    #[test]
    fn the_first_answer_comes_back_for_the_same_call_only() {
        let mut ws = open(&scratch("replies"));
        let call = call_hash("save_items", &json!({"a": 1}));
        keep(&ws, &id("g_1"), "r1", call.clone(), &json!({"n": 1}), Proof::default()).unwrap();
        let mut find = |grant: &str, request: &str, call: &str| find(&mut ws, &id(grant), request, call);
        assert!(matches!(find("g_1", "r1", &call), Found::Reply(v) if v == json!({"n": 1})));
        assert!(matches!(find("g_1", "r1", "other"), Found::Mismatch));
        assert!(matches!(find("g_1", "r2", &call), Found::Nothing));
        assert!(matches!(find("g_2", "r1", &call), Found::Nothing));
    }

    #[test]
    fn an_answer_whose_work_was_lost_does_not_count() {
        let mut ws = open(&scratch("replies-proof"));
        let canvas = ws.boards.create(Info::new("Board"));
        let proof = |seq| Proof { canvas: Some((canvas.clone(), seq)), items: vec![] };
        keep(&ws, &id("g_1"), "lost", "c".into(), &json!(1), proof(4)).unwrap();
        keep(&ws, &id("g_1"), "kept", "c".into(), &json!(2), proof(0)).unwrap();
        assert!(matches!(find(&mut ws, &id("g_1"), "lost", "c"), Found::Nothing));
        assert!(matches!(find(&mut ws, &id("g_1"), "kept", "c"), Found::Reply(_)));
    }

    #[test]
    fn one_busy_agent_does_not_push_out_the_answers_of_another() {
        let ws = open(&scratch("replies-many"));
        let stored = |grant: &str, n: usize| Stored {
            grant: id(grant),
            request: format!("r{n}"),
            call: String::new(),
            reply: Value::Null,
            proof: Proof::default(),
        };
        let mut all = vec![stored("g_1", 0)];
        all.extend((0..KEEP + SLACK).map(|n| stored("g_2", n)));
        lines::replace(&path(&ws), &all).unwrap();
        keep(&ws, &id("g_2"), "last", String::new(), &Value::Null, Proof::default()).unwrap();
        let left: Vec<Stored> = lines::read(&path(&ws));
        assert_eq!(left.len(), KEEP + 1);
        assert_eq!((left[0].grant.as_str(), left[KEEP].request.as_str()), ("g_1", "last"));
        assert_eq!(left[1].request, format!("r{}", SLACK + 1));
    }
}
