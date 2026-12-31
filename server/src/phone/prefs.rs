use serde_json::{Value, json};

use super::knows::memory::{db, pref, set_pref};
use super::knows::{edit_json, only_admin, read_json, server_name, vouy, words};
use super::{Answer, Live, Place, helper, unknown};

const ASK: [(&str, &str, &str); 3] = [
    ("ask", "Commands and pushes", "Asks before it runs a command, pushes or changes files outside the project"),
    ("auto", "Only risky steps", "A second model checks each step and asks you only about risky ones"),
    ("full-access", "Nothing", "Never asks"),
];
const EFFORT: [(&str, &str); 6] = [("auto", "Auto"), ("low", "Low"), ("medium", "Medium"), ("high", "High"), ("xhigh", "Extra high"), ("max", "Max")];
const HELPERS: [u64; 5] = [4, 8, 16, 32, 50];
const SHORTEN: [u64; 3] = [45, 65, 80];
const KEEP_GOING: &str = "Persistent mode is ON: work autonomously end-to-end without stopping for routine check-ins, diagnose and fix build or test failures yourself, and only stop when the task is verified complete or truly blocked on user input.";
const PICTURE: [(&str, &str); 3] = [("openai/gpt-image-1", "GPT Image"), ("openai/dall-e-3", "DALL-E 3"), ("openrouter/black-forest-labs/flux.2-pro", "Flux 2 Pro")];

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    if verb == "set" && !at.admin() {
        return Err(only_admin());
    }
    let mut got = helper(at, &format!("prefs.{verb}"), ask).await?;
    got["can_set"] = json!(at.admin());
    if verb == "set" {
        at.tell("prefs");
    }
    Ok(got)
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    match verb {
        "get" => get(at),
        "set" => set(at, ask["key"].as_str().unwrap_or_default(), &ask["value"]).and_then(|()| get(at)),
        _ => Err(unknown()),
    }
}

pub fn hello(server: &crate::Server, who: &crate::WsIdentity) -> String {
    let at = Place { home: server.config.home(), work: server.config.work.clone() };
    with_keep_going(&at, super::team::words(server, who))
}

fn with_keep_going(at: &Place, words: String) -> String {
    let on = vouy(at).join("vouy.db").exists() && db(at).ok().and_then(|c| pref(&c, "persistent_mode")).and_then(|v| v.as_bool()).unwrap_or(false);
    match (on, words.is_empty()) {
        (false, _) => words,
        (true, true) => KEEP_GOING.into(),
        (true, false) => format!("{words} {KEEP_GOING}"),
    }
}

fn speech() -> [(String, String); 2] {
    let here = server_name().map_or_else(|| "On this server".to_string(), |n| format!("On {n}"));
    [("local/kokoro".into(), here), ("openai/tts-1".into(), "OpenAI".into())]
}

fn get(at: &Place) -> Answer {
    let settings = read_json(&vouy(at).join("settings.json"));
    let conn = db(at)?;
    let ask = match settings["permission_mode"].as_str() {
        Some("yolo") => "full-access",
        Some(m) if ASK.iter().any(|a| a.0 == m) => m,
        _ => "ask",
    };
    let effort = settings["effort"].as_str().map(str::trim).filter(|e| !e.is_empty()).unwrap_or("auto");
    let effort_title = EFFORT.iter().find(|c| c.0 == effort).map_or_else(|| words(effort), |c| c.1.to_string());
    let flag = |k: &str, d: bool| pref(&conn, k).and_then(|v| v.as_bool()).unwrap_or(d);
    let picture = pref(&conn, "image_model").and_then(|v| v.as_str().map(str::to_string)).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| PICTURE[0].0.into());
    let sound = pref(&conn, "audio_model").and_then(|v| v.as_str().map(str::to_string)).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "local/kokoro".into());
    let voices = speech();
    let picture_title = PICTURE.iter().find(|c| c.0 == picture).map_or_else(|| picture.rsplit('/').next().unwrap_or_default().to_string(), |c| c.1.to_string());
    let speech_title = voices.iter().find(|c| c.0 == sound).map_or_else(|| sound.rsplit('/').next().unwrap_or_default().to_string(), |c| c.1.clone());
    Ok(json!({
        "can_set": true,
        "ask_before": ask, "ask_before_title": ASK.iter().find(|a| a.0 == ask).map_or("", |a| a.1),
        "ask_before_choices": ASK.iter().map(|(id, t, about)| json!({"id": id, "title": t, "about": about})).collect::<Vec<_>>(),
        "effort": effort, "effort_title": effort_title,
        "effort_choices": EFFORT.iter().map(|(id, t)| json!({"id": id, "title": t})).collect::<Vec<_>>(),
        "helpers": pref(&conn, "max_concurrent_agents").and_then(|v| v.as_u64()).unwrap_or(8).clamp(1, 50), "helpers_choices": HELPERS,
        "keep_going": flag("persistent_mode", false),
        "shorten": true, "shorten_at": settings["auto_compact_percent"].as_u64().unwrap_or(65).clamp(10, 80), "shorten_choices": SHORTEN,
        "several": flag("agent_team", true),
        "computer": flag("computer_use", true),
        "picture": picture, "picture_title": picture_title,
        "picture_choices": PICTURE.iter().map(|(id, t)| json!({"id": id, "title": t})).collect::<Vec<_>>(),
        "speech": sound, "speech_title": speech_title,
        "speech_choices": voices.iter().map(|(id, t)| json!({"id": id, "title": t})).collect::<Vec<_>>(),
    }))
}

fn engine_setting(at: &Place, key: &str, value: Option<Value>) -> Result<(), String> {
    edit_json(&vouy(at).join("settings.json"), "settings.lock", |v| {
        match (value, v.as_object_mut()) {
            (Some(x), Some(o)) => {
                o.insert(key.into(), x);
            }
            (None, Some(o)) => {
                o.remove(key);
            }
            _ => {}
        }
        Ok(())
    })
}

fn set(at: &Place, key: &str, value: &Value) -> Result<(), String> {
    let pick = |ids: &[&str]| value.as_str().filter(|v| ids.contains(v)).map(str::to_string).ok_or_else(|| "That isn't one of the choices.".to_string());
    let switch = || value.as_bool().ok_or_else(|| "Say on or off.".to_string());
    match key {
        "ask_before" => engine_setting(at, "permission_mode", Some(json!(pick(&ASK.map(|a| a.0))?))),
        "effort" => {
            let e = pick(&EFFORT.map(|e| e.0))?;
            engine_setting(at, "effort", (e != "auto").then(|| json!(e)))
        }
        "shorten_at" => {
            let n = value.as_u64().filter(|n| (10..=80).contains(n)).ok_or("Choose between 10 and 80 percent.")?;
            engine_setting(at, "auto_compact_percent", Some(json!(n)))
        }
        "shorten" => Err("Vouy always shortens long chats. You can choose when.".into()),
        "helpers" => {
            let n = value.as_u64().filter(|n| HELPERS.contains(n)).ok_or("That isn't one of the choices.")?;
            set_pref(&db(at)?, "max_concurrent_agents", &json!(n))
        }
        "keep_going" => set_pref(&db(at)?, "persistent_mode", &json!(switch()?)),
        "several" => set_pref(&db(at)?, "agent_team", &json!(switch()?)),
        "computer" => set_pref(&db(at)?, "computer_use", &json!(switch()?)),
        "picture" => set_pref(&db(at)?, "image_model", &json!(pick(&PICTURE.map(|p| p.0))?)),
        "speech" => set_pref(&db(at)?, "audio_model", &json!(pick(&["local/kokoro", "openai/tts-1"])?)),
        _ => Err("Vouy doesn't have that setting.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::knows::tests::place;
    use super::*;

    #[test]
    fn prefs_live_where_the_engine_and_desktop_read_them() {
        let at = place("prefs");
        let path = vouy(&at).join("settings.json");
        std::fs::write(&path, r#"{"theme":"dark","permission_mode":"yolo","auto_compact_percent":65}"#).unwrap();
        let p = get(&at).unwrap();
        assert_eq!((p["ask_before"].as_str(), p["effort"].as_str(), p["helpers"].as_u64(), p["several"].as_bool()), (Some("full-access"), Some("auto"), Some(8), Some(true)));
        for (k, v) in [("ask_before", json!("ask")), ("effort", json!("high")), ("shorten_at", json!(45)), ("helpers", json!(4)), ("keep_going", json!(true)), ("several", json!(false)), ("picture", json!("openai/dall-e-3")), ("speech", json!("openai/tts-1"))] {
            answer(&at, "set", &json!({"key": k, "value": v})).unwrap();
        }
        let s = read_json(&path);
        assert_eq!((s["theme"].as_str(), s["permission_mode"].as_str(), s["effort"].as_str(), s["auto_compact_percent"].as_u64()), (Some("dark"), Some("ask"), Some("high"), Some(45)));
        let p = get(&at).unwrap();
        assert_eq!((p["helpers"].as_u64(), p["keep_going"].as_bool(), p["several"].as_bool(), p["picture_title"].as_str(), p["speech_title"].as_str()), (Some(4), Some(true), Some(false), Some("DALL-E 3"), Some("OpenAI")));
        answer(&at, "set", &json!({"key": "effort", "value": "auto"})).unwrap();
        assert!(read_json(&path).get("effort").is_none());
        assert!(answer(&at, "set", &json!({"key": "shorten", "value": false})).is_err());
        assert!(answer(&at, "set", &json!({"key": "helpers", "value": 7})).is_err());
        assert!(answer(&at, "set", &json!({"key": "ask_before", "value": "yolo"})).is_err());
        assert!(answer(&at, "set", &json!({"key": "theme", "value": "x"})).is_err());
        assert_eq!(pref(&db(&at).unwrap(), "max_concurrent_agents"), Some(json!(4)));
    }

    #[test]
    fn keep_going_reaches_the_engine_of_the_next_task() {
        let at = place("keep");
        assert_eq!(with_keep_going(&at, String::new()), "");
        assert!(!vouy(&at).join("vouy.db").exists());
        answer(&at, "set", &json!({"key": "keep_going", "value": true})).unwrap();
        assert_eq!(with_keep_going(&at, String::new()), KEEP_GOING);
        assert_eq!(with_keep_going(&at, "The person you work with is Sam.".into()), format!("The person you work with is Sam. {KEEP_GOING}"));
        answer(&at, "set", &json!({"key": "keep_going", "value": false})).unwrap();
        assert_eq!(with_keep_going(&at, "Hi.".into()), "Hi.");
        assert!(include_str!("../../../app/src/engine.rs").contains(KEEP_GOING));
    }
}
