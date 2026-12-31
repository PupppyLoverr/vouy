use std::sync::Mutex;

use serde_json::{Value, json};

use super::super::Answer;
use super::tide::{every_words, clock_of};
use crate::demo::NOW;

struct Day {
    tides: Vec<Value>,
    runs: Vec<Value>,
    flocks: Vec<Value>,
    next: u32,
}

static DAY: Mutex<Option<Day>> = Mutex::new(None);

pub fn reset() {
    *DAY.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

const MIDNIGHT: i64 = NOW - NOW % 86_400;

fn tide(id: &str, set: Value) -> Value {
    let mut t = json!({
        "id": id, "name": "", "prompt": "", "repeat": "daily", "at": "09:00", "days": [], "every": 0,
        "on": true, "running": false, "project": null, "access": "read", "model": null, "notify": true,
    });
    for (k, v) in set.as_object().into_iter().flatten() {
        t[k] = v.clone();
    }
    fill(&mut t);
    t
}

fn fill(t: &mut Value) {
    let repeat = t["repeat"].as_str().unwrap_or("daily").to_string();
    let at = t["at"].as_str().unwrap_or("09:00").to_string();
    let every = t["every"].as_i64().unwrap_or(0);
    let (h, m) = clock_of(&at).unwrap_or((9, 0));
    let shown = format!("{h}:{m:02}");
    t["when"] = json!(match repeat.as_str() {
        "weekdays" => format!("Weekdays at {shown}"),
        "days" => {
            const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
            let names: Vec<&str> = t["days"].as_array().into_iter().flatten().filter_map(Value::as_u64).filter_map(|d| NAMES.get((d as usize).wrapping_sub(1)).copied()).collect();
            match names.split_last() {
                Some((last, rest)) if !rest.is_empty() => format!("{} and {last} at {shown}", rest.join(", ")),
                _ => format!("{} at {shown}", names.join("")),
            }
        }
        "every" => every_words(every),
        _ => format!("Every day at {shown}"),
    });
    let access = t["access"].as_str().unwrap_or("read").to_string();
    t["allowed"] = json!(match access.as_str() {
        "edit" => "Can edit files",
        "full" => "Can do anything",
        _ => "Only read",
    });
    let on = t["on"].as_bool().unwrap_or(true);
    let next = if repeat == "every" {
        NOW + every.max(60)
    } else {
        let today = MIDNIGHT + h * 3600 + m * 60;
        if today > NOW { today } else { today + 86_400 }
    };
    t["next"] = if on { json!(next) } else { Value::Null };
}

fn first() -> Day {
    let tides = vec![
        tide("tide-1", json!({"name": "Morning brief", "prompt": "Brief me on mail and calendar.", "at": "08:00"})),
        tide("tide-2", json!({"name": "What changed in aurora", "prompt": "Tell me what changed in aurora since yesterday.", "at": "09:40", "running": true, "project": "aurora"})),
        tide("tide-3", json!({"name": "Look for bugs", "prompt": "Look for bugs in the last commits.", "repeat": "every", "at": "", "every": 7200, "on": false, "project": "aurora", "notify": false})),
    ];
    let runs = vec![
        json!({"tide": "tide-2", "name": "What changed in aurora", "state": "running", "started": NOW - 60, "ended": null, "seconds": null, "session": null, "by": "server"}),
        json!({"tide": "tide-1", "name": "Morning brief", "state": "ok", "started": MIDNIGHT + 8 * 3600, "ended": MIDNIGHT + 8 * 3600 + 41, "seconds": 41, "session": "brief", "by": "server"}),
    ];
    let flock = json!({
        "id": "flock-19a3f-1",
        "title": "Add card payments to the checkout.",
        "goal": "Add card payments to the checkout.",
        "project": "aurora",
        "status": "running",
        "started": NOW - 600,
        "lead": {"model": "claude-opus-5-5", "model_name": "Opus 5.5"},
        "parts": [
            {"id": "payment-form", "name": "Payment form", "model": "claude-opus-5-5", "model_name": "Opus 5.5", "state": "working", "doing": "Writing the card fields", "files": 0, "after": null, "session": "button"},
            {"id": "receipts", "name": "Receipts", "model": "gpt-6", "model_name": "GPT-6", "state": "done", "doing": "4 files changed", "files": 4, "after": null, "session": "release"},
            {"id": "tests", "name": "Tests", "model": "gemini-3-pro", "model_name": "Gemini 3 Pro", "state": "waiting", "doing": "Waiting for the form", "files": 0, "after": "payment-form", "session": null}
        ],
        "board": [
            {"seq": 7, "from": "receipts", "name": "Receipts", "model_name": "GPT-6", "text": "Receipts are ready to merge", "at": NOW - 120, "done": true},
            {"seq": 5, "from": "lead", "name": "Lead", "model_name": "Opus 5.5", "text": "Use the euro format from money.ts", "at": NOW - 540, "done": false}
        ],
        "result": null,
        "merge": {"can": false, "why": "Two parts are still working."},
        "git": true,
        "more": false
    });
    Day { tides, runs, flocks: vec![flock], next: 4 }
}

fn arg<'a>(ask: &'a Value, key: &str) -> &'a str {
    ask[key].as_str().unwrap_or_default()
}

fn find(list: &mut [Value], id: &str) -> Option<usize> {
    list.iter().position(|t| t["id"] == id)
}

fn change(t: &mut Value, ask: &Value) {
    for key in ["name", "prompt", "repeat", "at", "days", "every", "project", "access", "model", "notify"] {
        if let Some(v) = ask.get(key) {
            t[key] = v.clone();
        }
    }
    if t["name"].as_str().is_none_or(str::is_empty) {
        let p = t["prompt"].as_str().unwrap_or_default();
        let short: String = p.split_whitespace().take(5).collect::<Vec<_>>().join(" ");
        t["name"] = json!(short.trim_end_matches(['.', ',']));
    }
    fill(t);
}

pub fn read(text: &str) -> (String, String, i64, String) {
    let low = text.to_lowercase();
    let words: Vec<&str> = low.split_whitespace().collect();
    let mut repeat = "daily".to_string();
    let mut every = 0;
    let mut at = "09:00".to_string();
    if low.contains("weekday") {
        repeat = "weekdays".into();
    }
    if low.contains("each morning") || low.contains("every morning") {
        at = "08:00".into();
    }
    if low.contains("every evening") {
        at = "18:00".into();
    }
    let mut used = Vec::new();
    for (i, w) in words.iter().enumerate() {
        if *w == "every" {
            let n = words.get(i + 1).and_then(|x| x.parse::<i64>().ok());
            let unit = words.get(if n.is_some() { i + 2 } else { i + 1 }).copied().unwrap_or_default();
            let size = if unit.starts_with("hour") {
                3600
            } else if unit.starts_with("minute") {
                60
            } else {
                0
            };
            if size > 0 {
                repeat = "every".into();
                every = n.unwrap_or(1) * size;
                used.extend(i..=i + 1 + usize::from(n.is_some()));
            }
        }
        if *w == "at"
            && let Some(next) = words.get(i + 1)
        {
            let pm = next.ends_with("pm") || words.get(i + 2).is_some_and(|x| *x == "pm");
            let bare = next.trim_end_matches("am").trim_end_matches("pm").replace('.', ":");
            let (h, m) = match bare.split_once(':') {
                Some((h, m)) => (h.parse::<i64>().ok(), m.parse::<i64>().ok()),
                None => (bare.parse::<i64>().ok(), Some(0)),
            };
            if let (Some(h), Some(m)) = (h, m) {
                let h = if pm && h < 12 { h + 12 } else { h };
                at = format!("{:02}:{:02}", h.min(23), m.min(59));
                used.extend([i, i + 1]);
            }
        }
    }
    let skip = ["every", "day", "daily", "weekday", "weekdays", "morning", "evening", "each", "on", "am", "pm"];
    let rest: Vec<&str> = text
        .split_whitespace()
        .enumerate()
        .filter(|(i, w)| !used.contains(i) && !skip.contains(&w.to_lowercase().as_str()))
        .map(|(_, w)| w)
        .collect();
    let mut prompt = rest.join(" ");
    if let Some(f) = prompt.chars().next() {
        prompt = f.to_uppercase().chain(prompt.chars().skip(1)).collect();
    }
    (prompt, repeat, every, at)
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    let mut g = DAY.lock().unwrap_or_else(|e| e.into_inner());
    let day = g.get_or_insert_with(first);
    let id = arg(ask, if op.starts_with("tides.") { "tide" } else { "flock" }).to_string();
    let missing = || Some(Err("That Tide isn't there anymore.".to_string()));
    let no_flock = || Some(Err("That Flock isn't there anymore.".to_string()));
    Some(Ok(match op {
        "tides.list" => json!({"tides": day.tides, "runs": day.runs, "zone": 0, "runner": "server", "cut": false}),
        "tides.new" | "tides.ask" => {
            if day.tides.len() >= 16 {
                return Some(Err("Too many Tides. Remove one first.".into()));
            }
            let mut ask = ask.clone();
            let mut heard = String::new();
            if op == "tides.ask" {
                let (prompt, repeat, every, at) = read(arg(&ask, "text"));
                ask = json!({"prompt": prompt, "repeat": repeat, "every": every, "at": at, "project": ask["project"]});
            }
            if ask["repeat"] == "days" && ask["days"].as_array().is_none_or(Vec::is_empty) {
                return Some(Err("Pick at least one day.".into()));
            }
            if arg(&ask, "prompt").trim().is_empty() {
                return Some(Err("A Tide needs something to do.".into()));
            }
            let mut t = tide(&format!("tide-{}", day.next), json!({}));
            day.next += 1;
            change(&mut t, &ask);
            if op == "tides.ask" {
                heard = t["when"].as_str().unwrap_or_default().to_string();
            }
            day.tides.push(t.clone());
            if op == "tides.ask" { json!({"tide": t, "heard": heard}) } else { json!({"tide": t}) }
        }
        "tides.edit" | "tides.set" => {
            let Some(i) = find(&mut day.tides, &id) else { return missing() };
            let t = &mut day.tides[i];
            if op == "tides.set" {
                t["on"] = json!(ask["on"].as_bool().unwrap_or(true));
                fill(t);
            } else {
                if ask["repeat"] == "days" && ask["days"].as_array().is_none_or(Vec::is_empty) {
                    return Some(Err("Pick at least one day.".into()));
                }
                change(t, ask);
            }
            json!({"tide": t})
        }
        "tides.delete" => {
            let Some(i) = find(&mut day.tides, &id) else { return missing() };
            day.tides.remove(i);
            json!({})
        }
        "tides.run" => {
            let Some(i) = find(&mut day.tides, &id) else { return missing() };
            if day.tides[i]["running"] == true {
                return Some(Err("This Tide is running now.".into()));
            }
            day.tides[i]["running"] = json!(true);
            let run = json!({"tide": id, "name": day.tides[i]["name"], "state": "running", "started": crate::core::now(), "ended": null, "seconds": null, "session": null, "by": "server"});
            day.runs.insert(0, run.clone());
            json!({"run": run})
        }
        "flock.list" => {
            let flocks: Vec<Value> = day
                .flocks
                .iter()
                .map(|f| {
                    json!({"id": f["id"], "title": f["title"], "status": f["status"], "started": f["started"], "parts": f["parts"].as_array().map_or(0, Vec::len), "project": f["project"], "lead_name": f["lead"]["model_name"]})
                })
                .collect();
            json!({"flocks": flocks})
        }
        "flock.get" => {
            let Some(i) = find(&mut day.flocks, &id) else { return no_flock() };
            day.flocks[i].clone()
        }
        "flock.start" => {
            let goal = arg(ask, "goal").trim().to_string();
            if goal.is_empty() {
                return Some(Err("A Flock needs a goal.".into()));
            }
            let fid = format!("flock-{}", day.next);
            day.next += 1;
            let now = crate::core::now();
            let f = json!({
                "id": fid, "title": goal, "goal": goal, "project": ask["project"].as_str().unwrap_or("aurora"), "status": "planning", "started": now,
                "lead": {"model": "claude-opus-5-5", "model_name": "Opus 5.5"},
                "parts": [], "board": [{"seq": 1, "from": "lead", "name": "Lead", "model_name": "Opus 5.5", "text": "Splitting the goal into parts", "at": now, "done": false}],
                "result": null, "merge": {"can": false, "why": "The lead is still splitting the work."}, "git": true, "more": false
            });
            day.flocks.insert(0, f.clone());
            f
        }
        "flock.say" => {
            let Some(i) = find(&mut day.flocks, &id) else { return no_flock() };
            let f = &mut day.flocks[i];
            let seq = f["board"].as_array().and_then(|b| b.first()).and_then(|p| p["seq"].as_i64()).unwrap_or(0) + 1;
            if let Some(b) = f["board"].as_array_mut() {
                b.insert(0, json!({"seq": seq, "from": "you", "name": "You", "model_name": "You", "text": arg(ask, "text"), "at": crate::core::now(), "done": false}));
            }
            json!({"seq": seq})
        }
        "flock.stop" => {
            let Some(i) = find(&mut day.flocks, &id) else { return no_flock() };
            let f = &mut day.flocks[i];
            f["status"] = json!("stopped");
            for p in f["parts"].as_array_mut().into_iter().flatten() {
                if p["state"] == "working" || p["state"] == "waiting" {
                    p["state"] = json!("stopped");
                    p["doing"] = json!("Stopped");
                }
            }
            f["merge"] = json!({"can": false, "why": "This Flock was stopped."});
            f.clone()
        }
        "flock.merge" => {
            let Some(i) = find(&mut day.flocks, &id) else { return no_flock() };
            let f = &mut day.flocks[i];
            if f["merge"]["can"] != true {
                return Some(Err("This Flock is not ready to merge yet.".into()));
            }
            f["status"] = json!("merged");
            f["merge"] = json!({"can": false, "why": "Already merged."});
            let merged: Vec<Value> = f["parts"].as_array().into_iter().flatten().map(|p| p["id"].clone()).collect();
            let files: i64 = f["parts"].as_array().into_iter().flatten().filter_map(|p| p["files"].as_i64()).sum();
            json!({"merged": merged, "files": files, "flock": f})
        }
        "flock.delete" => {
            let Some(i) = find(&mut day.flocks, &id) else { return no_flock() };
            if matches!(day.flocks[i]["status"].as_str(), Some("planning" | "running")) {
                return Some(Err("Stop this Flock first.".into()));
            }
            day.flocks.remove(i);
            json!({})
        }
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_become_a_schedule() {
        let (p, r, e, a) = read("every weekday at 9 check the open pull requests");
        assert_eq!((r.as_str(), e, a.as_str()), ("weekdays", 0, "09:00"));
        assert_eq!(p, "Check the open pull requests");
        let (_, r, e, _) = read("look for bugs every 2 hours");
        assert_eq!((r.as_str(), e), ("every", 7200));
        let (_, _, _, a) = read("water the plants at 8.30 pm");
        assert_eq!(a, "20:30");
    }

    #[test]
    fn the_day_answers_in_the_contract_shape() {
        let list = demo("tides.list", &json!({})).and_then(Result::ok).unwrap_or_default();
        assert_eq!(list["tides"][0]["when"], "Every day at 8:00");
        assert_eq!(list["tides"][2]["when"], "Every 2 hours");
        assert_eq!(list["tides"][2]["next"], Value::Null);
        let t = demo("tides.new", &json!({"prompt": "Water", "repeat": "days", "days": [1, 3, 5], "at": "09:00"})).and_then(Result::ok).unwrap_or_default();
        assert_eq!(t["tide"]["when"], "Mon, Wed and Fri at 9:00");
        assert!(demo("tides.new", &json!({"prompt": "Water", "repeat": "days", "days": []})).is_some_and(|r| r.is_err()));
        let f = demo("flock.get", &json!({"flock": "flock-19a3f-1"})).and_then(Result::ok).unwrap_or_default();
        assert_eq!(f["parts"][0]["model_name"], "Opus 5.5");
        assert!(demo("flock.merge", &json!({"flock": "flock-19a3f-1"})).is_some_and(|r| r.is_err()));
    }
}
