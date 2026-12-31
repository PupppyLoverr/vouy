use serde_json::{Value, json};

use super::super::Live;
use super::super::crew::kit;

fn words(v: &Value, k: &str) -> String {
    v[k].as_str().map(str::trim).unwrap_or_default().to_string()
}

fn access(raw: &str) -> &'static str {
    match raw {
        "full" => "full",
        "workspace" | "edit" => "edit",
        _ => "read",
    }
}

fn failed(e: String) -> Value {
    json!({"ok": false, "error": e})
}

async fn find(at: &Live, args: &Value) -> Result<Value, String> {
    let want = [words(args, "id"), words(args, "name")];
    if want.iter().all(String::is_empty) {
        return Err("Missing required field: id".into());
    }
    let all = super::super::tides::live(at, "list", &json!({})).await?;
    all["tides"].as_array().into_iter().flatten()
        .find(|t| want.iter().any(|w| !w.is_empty() && (t["id"].as_str() == Some(w) || t["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(w)))))
        .cloned()
        .ok_or_else(|| "No Tide has that id or name.".into())
}

pub async fn run(at: &Live, cwd: &str, args: &Value) -> Value {
    match args["action"].as_str().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "list" => match super::super::tides::live(at, "list", &json!({})).await {
            Ok(v) => json!({"ok": true, "tides": v["tides"]}),
            Err(e) => failed(e),
        },
        "create" => {
            let prompt = words(args, "prompt");
            if prompt.is_empty() {
                return failed("Missing required field: prompt".into());
            }
            let schedule = Some(words(args, "schedule")).filter(|s| !s.is_empty()).unwrap_or_else(|| "1d".into());
            let Some((repeat, time, days, every)) = super::super::tides::schedule(&schedule) else {
                return failed(format!("Vouy can't read the schedule '{schedule}'. Use 'daily 09:00', 'every 2h' or 'weekdays 08:30'."));
            };
            let folder = Some(words(args, "cwd")).filter(|c| !c.is_empty()).unwrap_or_else(|| cwd.to_string());
            let project = kit::project_name(&at.server.config.work, &folder).unwrap_or_default();
            let name = Some(words(args, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| prompt.chars().take(50).collect());
            let ask = json!({"prompt": prompt, "name": name, "project": project, "access": access(&words(args, "access")), "model": args["model"], "repeat": repeat, "at": time, "days": days, "every": every});
            match super::super::tides::live(at, "new", &ask).await {
                Ok(v) => json!({"ok": true, "id": v["tide"]["id"], "name": name, "project": project, "access": access(&words(args, "access")), "schedule": schedule}),
                Err(e) => failed(e),
            }
        }
        verb @ ("run" | "pause" | "resume" | "delete" | "remove" | "set_access") => {
            let t = match find(at, args).await {
                Ok(t) => t,
                Err(e) => return failed(e),
            };
            let id = t["id"].clone();
            let got = match verb {
                "run" => super::super::tides::live(at, "run", &json!({"tide": id})).await,
                "pause" => super::super::tides::live(at, "set", &json!({"tide": id, "on": false})).await,
                "resume" => super::super::tides::live(at, "set", &json!({"tide": id, "on": true})).await,
                "set_access" => super::super::tides::live(at, "edit", &json!({"tide": id, "access": access(&words(args, "access"))})).await,
                _ => super::super::tides::live(at, "delete", &json!({"tide": id})).await,
            };
            match got {
                Ok(_) => json!({"ok": true, "id": id, "action": verb}),
                Err(e) => failed(e),
            }
        }
        other => failed(format!("Unknown tides action: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_words_match_the_desktop() {
        assert_eq!(access("workspace"), "edit");
        assert_eq!(access("full"), "full");
        assert_eq!(access("readonly"), "read");
        assert_eq!(access(""), "read");
    }
}
