use serde_json::json;

use super::compose::Commands;
use super::pick::Model;
use super::search::Search;
use crate::app::{Cx, How, Route};
use crate::core::TaskState;
use crate::view::RowKind;

const SCREENS: [&str; 6] = ["flock", "usage", "today", "permissions", "retry", "find"];

pub fn split(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim_start().strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = &rest[..end];
    (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))).then(|| (name, rest[end..].trim()))
}

pub fn score(q: &str, name: &str, about: &str) -> Option<usize> {
    let name = name.to_lowercase();
    if name.starts_with(q) {
        Some(0)
    } else if name.contains(q) {
        Some(1)
    } else {
        about.to_lowercase().contains(q).then_some(2)
    }
}

pub fn filtered(all: Vec<(String, String)>, q: &str) -> Vec<(String, String)> {
    let mut found: Vec<(usize, (String, String))> = all.into_iter().filter_map(|c| score(q, &c.0, &c.1).map(|s| (s, c))).collect();
    if !q.is_empty() {
        found.sort_by_key(|(s, _)| *s);
    }
    found.into_iter().map(|(_, c)| c).collect()
}

pub fn merged(server: Option<&Commands>, task: &[(String, String)]) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = server.into_iter().flat_map(|l| l.items.iter()).map(|c| (c.name.clone(), c.about.clone())).collect();
    for (name, about) in task {
        if !all.iter().any(|(n, _)| n == name) {
            all.push((name.clone(), about.clone()));
        }
    }
    all
}

pub fn listed(cx: &mut Cx, key: &str) -> (Vec<(String, String)>, bool, Option<String>) {
    let task: Vec<(String, String)> = cx.task(key).map(|t| t.view(u64::MAX).commands.iter().map(|c| (c.name.clone(), c.detail.clone())).collect()).unwrap_or_default();
    let got = cx.get::<Commands>("knows.commands", json!({}));
    (merged(got.data.as_deref(), &task), got.busy, got.error.clone())
}

pub fn last_said(rows: &[crate::view::Row], order: &[i64]) -> Option<String> {
    order.iter().rev().find_map(|id| rows.iter().find(|r| r.id == *id).and_then(|r| match &r.kind {
        RowKind::User { text, .. } if !text.trim().is_empty() => Some(text.clone()),
        _ => None,
    }))
}

pub fn last_pictures(rows: &[crate::view::Row], order: &[i64]) -> u32 {
    order.iter().rev().find_map(|id| rows.iter().find(|r| r.id == *id).and_then(|r| match &r.kind {
        RowKind::User { text, pictures, .. } if !text.trim().is_empty() => Some(*pictures),
        _ => None,
    })).unwrap_or(0)
}

fn need_task(cx: &mut Cx, key: &str) -> bool {
    if cx.task(key).is_none() {
        cx.sorry("Open a task first.");
        return false;
    }
    true
}

pub fn retry(cx: &mut Cx, key: &str) {
    let Some(task) = cx.task(key) else { return cx.sorry("Open a task first.") };
    let v = task.view(0);
    if matches!(v.state, TaskState::Working) {
        return cx.sorry("Wait for this reply to finish, or stop it first.");
    }
    if last_said(&v.changed, &v.order).is_none() {
        return cx.sorry("Send a message first, then try it with another model.");
    }
    if last_pictures(&v.changed, &v.order) > 0 {
        return cx.sorry("That message had pictures. Send it again with them and pick the model first.");
    }
    cx.present(Model { key: key.to_string(), again: true }, How::Sheet);
}

pub fn find(cx: &mut Cx, key: &str, words: &str) {
    if !need_task(cx, key) {
        return;
    }
    cx.draft(&super::search::in_task(key)).text = words.to_string();
    cx.present(Search::in_task(key), How::Push);
}

fn flock(cx: &mut Cx, key: &str, goal: &str) {
    if goal.is_empty() {
        return cx.open(Route::Flock(None));
    }
    let project = cx.task(key).map(|t| crate::view::base(&t.cwd()).to_string()).filter(|p| !p.is_empty());
    crate::screens::voice::start_flock(cx, goal.to_string(), project);
}

fn run(cx: &mut Cx, key: &str, name: &str, words: &str) {
    match name {
        "flock" => flock(cx, key, words),
        "usage" => cx.open(Route::Usage),
        "today" => cx.open(Route::Today),
        "permissions" => cx.open(Route::Runtime),
        "retry" => retry(cx, key),
        _ => find(cx, key, words),
    }
}

fn yours(list: &Commands, name: &str) -> bool {
    list.items.iter().any(|c| c.name == name && c.kind == "yours")
}

fn built_in(cx: &mut Cx, name: &str) -> bool {
    SCREENS.contains(&name) && !cx.get::<Commands>("knows.commands", json!({})).data.is_some_and(|l| yours(&l, name))
}

pub fn pick(cx: &mut Cx, key: &str, name: &str) {
    if built_in(cx, name) {
        cx.draft(key).text.clear();
        return run(cx, key, name, "");
    }
    cx.draft(key).text = format!("/{name} ");
    super::compose::added(cx, key);
}

pub fn typed(cx: &mut Cx, key: &str) -> bool {
    let text = cx.draft(key).text.clone();
    let Some((name, words)) = split(&text) else { return false };
    let (name, words) = (name.to_string(), words.to_string());
    if !built_in(cx, &name) {
        return false;
    }
    cx.draft(key).text.clear();
    run(cx, key, &name, &words);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::write::compose::Command;

    fn pair(n: &str, a: &str) -> (String, String) {
        (n.into(), a.into())
    }

    #[test]
    fn your_own_command_wins_over_a_page_of_the_same_name() {
        let of = |name: &str, kind: &str| Command { name: name.into(), kind: kind.into(), ..Default::default() };
        let list = Commands { items: vec![of("today", "yours"), of("usage", "app")] };
        assert!(yours(&list, "today") && !yours(&list, "usage") && !yours(&list, "find"));
    }

    #[test]
    fn names_count_before_words() {
        let all = vec![pair("compact", "Shorten the chat"), pair("review", "Look for mistakes"), pair("plan", "Plan first, then do it"), pair("explain", "Explain code in plain words")];
        let got: Vec<String> = filtered(all.clone(), "pla").into_iter().map(|c| c.0).collect();
        assert_eq!(got, ["plan", "explain"]);
        assert_eq!(filtered(all.clone(), "").len(), 4);
        assert_eq!(filtered(all.clone(), "mistakes")[0].0, "review");
        assert!(filtered(all, "zzz").is_empty());
    }

    #[test]
    fn the_server_order_comes_first() {
        let server = Commands { items: vec![Command { name: "compact".into(), about: "Shorten the chat".into(), ..Default::default() }, Command { name: "review".into(), about: "Look for mistakes".into(), ..Default::default() }] };
        let got = merged(Some(&server), &[pair("compact", "Summarize context into a fresh window"), pair("rename", "Rename")]);
        assert_eq!(got, [pair("compact", "Shorten the chat"), pair("review", "Look for mistakes"), pair("rename", "Rename")]);
    }

    #[test]
    fn a_reopened_task_shows_what_was_typed() {
        let raw = "<vouy-checkpoint>x</vouy-checkpoint>\n<vouy-command>Mode: /plan. First create a plan.</vouy-command>\n/plan a trip";
        assert_eq!(crate::session::visible(raw), "/plan a trip");
    }

    #[test]
    fn retry_knows_the_last_message_and_its_pictures() {
        use crate::view::Row;
        let user = |id: i64, text: &str, pictures: u32| Row { id, kind: RowKind::User { text: text.into(), pictures, key: None, waiting: false, failed: false } };
        let rows = vec![user(1, "first", 0), user(2, "with a picture", 1), user(3, "  ", 0)];
        assert_eq!(last_said(&rows, &[1, 2, 3]).as_deref(), Some("with a picture"));
        assert_eq!(last_pictures(&rows, &[1, 2, 3]), 1);
        assert_eq!(last_pictures(&rows, &[2, 1]), 0);
        assert_eq!(last_said(&rows, &[3]), None);
    }

    #[test]
    fn only_a_name_at_the_start_is_a_command() {
        assert_eq!(split("/find login page"), Some(("find", "login page")));
        assert_eq!(split("/retry"), Some(("retry", "")));
        assert_eq!(split("see /find"), None);
        assert_eq!(split("/ find"), None);
    }
}
