use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use serde_json::json;

use crate::app::{Attached, Draft};
use crate::core::{Core, Pick, Picture};
use crate::view::OptionView;

use super::compose::{Models, pick};

pub const REMOTE: &str = "vouy/remote";
const MOST_PICTURE: u64 = 8 * 1024 * 1024;
const MOST_TEXT: u64 = 200 * 1024;
pub const MOST_UPLOAD: u64 = 64 * 1024 * 1024;
const CHUNK: usize = 512 * 1024;

static SENT: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);

pub struct Up {
    pub core: Arc<Core>,
    pub server: String,
    pub cwd: String,
    pub all: bool,
}

pub fn progress() -> Option<u8> {
    let (sent, total) = (SENT.load(Ordering::Relaxed), TOTAL.load(Ordering::Relaxed));
    (total > 0).then(|| (sent.saturating_mul(100) / total).min(99) as u8)
}

fn sendable(f: &Attached) -> bool {
    matches!(f.mime.as_str(), "image/jpeg" | "image/png" | "image/gif" | "image/webp")
}

fn small_text(f: &Attached) -> bool {
    !f.picture() && f.size <= MOST_TEXT && std::fs::read(&f.path).is_ok_and(|b| std::str::from_utf8(&b).is_ok())
}

pub fn needs_upload(f: &Attached, all: bool) -> bool {
    !remote(f) && (all || !small_text(f))
}

async fn upload_one(up: &Up, f: &Attached) -> Result<String, String> {
    if f.size > MOST_UPLOAD {
        return Err(format!("{} is over 64 MB, too big to send from the phone.", f.name));
    }
    let path = f.path.clone();
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(path)).await.ok().and_then(Result::ok).ok_or_else(|| format!("Couldn't read {}.", f.name))?;
    let size = bytes.len() as u64;
    if size > MOST_UPLOAD {
        return Err(format!("{} is over 64 MB, too big to send from the phone.", f.name));
    }
    let (mut at, mut upload) = (0u64, serde_json::Value::Null);
    loop {
        let end = (at as usize + CHUNK).min(bytes.len());
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes[at as usize..end]);
        let ask = json!({"op": "files.upload", "cwd": up.cwd, "name": f.name, "size": size, "at": at, "data": data, "upload": upload});
        let got = up.core.call(&up.server, ask).await?;
        match step(at, end as u64, &got) {
            Step::Done(path) => {
                SENT.fetch_add(size.saturating_sub(at), Ordering::Relaxed);
                return path.ok_or_else(|| format!("{} didn't arrive.", f.name));
            }
            Step::Stuck => return Err(format!("{} stopped arriving. Try again.", f.name)),
            Step::More(now, id) => {
                SENT.fetch_add(now.saturating_sub(at), Ordering::Relaxed);
                upload = id;
                at = now;
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Done(Option<String>),
    More(u64, serde_json::Value),
    Stuck,
}

fn step(at: u64, end: u64, got: &serde_json::Value) -> Step {
    let now = got["got"].as_u64().unwrap_or(0);
    if got["done"] == true {
        return Step::Done(got["path"].as_str().map(str::to_string));
    }
    if now <= at && end > at {
        return Step::Stuck;
    }
    Step::More(now, got["upload"].clone())
}

pub async fn upload(up: &Up, files: &[Attached]) -> Result<Vec<String>, String> {
    SENT.store(0, Ordering::Relaxed);
    TOTAL.store(files.iter().map(|f| f.size.max(1)).sum(), Ordering::Relaxed);
    let mut paths = Vec::new();
    let mut out = Ok(());
    for f in files {
        match upload_one(up, f).await {
            Ok(p) => paths.push(p),
            Err(e) => {
                out = Err(e);
                break;
            }
        }
    }
    TOTAL.store(0, Ordering::Relaxed);
    out.map(|()| paths)
}

fn mention(text: &mut String, path: &str) {
    if !text.is_empty() {
        text.push(' ');
    }
    text.push('@');
    text.push_str(path);
}

pub struct Ready {
    pub text: String,
    pub pictures: Vec<Picture>,
}

pub fn remote(f: &Attached) -> bool {
    f.mime == REMOTE
}

pub fn plain(d: &Draft) -> String {
    let mut text = d.text.trim_end().to_string();
    for f in d.files.iter().filter(|f| remote(f)) {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push('@');
        text.push_str(&f.path.display().to_string());
    }
    text
}

fn read_one(f: &Attached, text: &mut String, pictures: &mut Vec<Picture>) -> Result<(), String> {
    if remote(f) {
        return Ok(());
    }
    if sendable(f) {
        if f.size > MOST_PICTURE {
            return Err(format!("{} is over 8 MB, too big to send.", f.name));
        }
        let data = std::fs::read(&f.path).map_err(|_| format!("Couldn't read {}.", f.name))?;
        pictures.push(Picture { mime: f.mime.clone(), data });
        return Ok(());
    }
    if f.size > MOST_TEXT {
        return Err(format!("{} is too big to send from the phone. Add it from a project instead.", f.name));
    }
    let data = std::fs::read(&f.path).map_err(|_| format!("Couldn't read {}.", f.name))?;
    let body = String::from_utf8(data).map_err(|_| format!("{} is not text or a picture, so Vouy can't read it.", f.name))?;
    text.push_str(&format!("\n\n{}:\n```\n{}\n```", f.name, body.trim_end()));
    Ok(())
}

pub async fn prepare(d: Draft, up: Option<Up>) -> Result<Ready, String> {
    let (sent, d) = match &up {
        Some(up) => {
            let (check, all) = (d.clone(), up.all);
            let big: Vec<Attached> = tokio::task::spawn_blocking(move || check.files.iter().filter(|f| needs_upload(f, all)).cloned().collect()).await.unwrap_or_default();
            let paths = upload(up, &big).await?;
            let mut rest = d.clone();
            rest.files.retain(|f| !big.iter().any(|b| b.path == f.path) || (sendable(f) && f.size <= MOST_PICTURE));
            (paths, rest)
        }
        None => (Vec::new(), d),
    };
    let job = tokio::task::spawn_blocking(move || {
        let mut text = plain(&d);
        for p in &sent {
            mention(&mut text, p);
        }
        let mut pictures = Vec::new();
        for f in &d.files {
            read_one(f, &mut text, &mut pictures)?;
        }
        Ok(Ready { text, pictures })
    });
    job.await.unwrap_or_else(|_| Err("Couldn't get the files ready.".into()))
}

fn choose(o: &OptionView, wants: &[&str]) -> Option<String> {
    let low: Vec<String> = wants.iter().filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
    o.choices
        .iter()
        .find(|c| low.iter().any(|w| c.value.to_lowercase() == *w || c.name.to_lowercase() == *w))
        .or_else(|| o.choices.iter().find(|c| low.iter().any(|w| c.value.to_lowercase().contains(w.as_str()))))
        .map(|c| c.value.clone())
}

pub fn model_value(o: &OptionView, d: &Draft, models: Option<&Models>) -> Option<String> {
    models.and_then(|m| m.picked(d)).and_then(|m| choose(o, &[&m.model, &m.name]))
}

pub fn plan_first(options: &[OptionView]) -> Option<Pick> {
    let o = options.iter().find(|o| o.category == "mode")?;
    choose(o, &["plan", "Plan only"]).map(|value| Pick { option: o.id.clone(), value })
}

pub fn picks(options: &[OptionView], d: &Draft, models: Option<&Models>) -> Vec<Pick> {
    let mut out = Vec::new();
    let model = models.and_then(|m| m.picked(d));
    let effort = models.map(|m| m.effort(d)).or_else(|| pick(d, "effort").map(str::to_string)).unwrap_or_default();
    for o in options {
        let id = o.id.to_lowercase();
        let value = match o.category.as_str() {
            "model" => model.and_then(|m| choose(o, &[&m.model, &m.name])),
            "thought_level" => choose(o, &[&effort]),
            "mode" if d.plan => choose(o, &["plan", "Plan only"]),
            _ if id.contains("effort") => choose(o, &[&effort]),
            _ if id == "fast" => pick(d, "fast").and_then(|v| if v == "true" { choose(o, &["true", "on"]) } else { choose(o, &["false", "off"]) }),
            _ => None,
        };
        if let Some(value) = value.filter(|v| *v != o.current) {
            out.push(Pick { option: o.id.clone(), value });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::ChoiceView;

    fn option(id: &str, category: &str, current: &str, choices: &[(&str, &str)]) -> OptionView {
        OptionView {
            id: id.into(),
            name: id.into(),
            category: category.into(),
            current: current.into(),
            current_name: current.into(),
            choices: choices.iter().map(|(v, n)| ChoiceView { value: (*v).into(), name: (*n).into(), group: None }).collect(),
        }
    }

    #[test]
    fn plan_first_asks_for_plan_mode() {
        let opts = [option("mode", "mode", "ask", &[("ask", "Ask first"), ("plan", "Plan only")])];
        let mut d = Draft { plan: true, ..Default::default() };
        let got = picks(&opts, &d, None);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].value, "plan");
        d.plan = false;
        assert!(picks(&opts, &d, None).is_empty());
    }

    #[test]
    fn effort_matches_by_value() {
        let opts = [option("reasoning_effort", "other", "medium", &[("low", "Low"), ("medium", "Medium"), ("high", "High")])];
        let mut d = Draft::default();
        d.picks.push(("effort".into(), "high".into()));
        let got = picks(&opts, &d, None);
        assert_eq!(got[0].value, "high");
    }

    #[test]
    fn fast_mode_goes_both_ways() {
        let opts = [option("fast", "other", "true", &[("true", "On"), ("false", "Off")])];
        let mut d = Draft::default();
        assert!(picks(&opts, &d, None).is_empty());
        d.picks.push(("fast".into(), "false".into()));
        assert_eq!(picks(&opts, &d, None)[0].value, "false");
    }

    #[test]
    fn only_files_that_are_not_small_text_are_uploaded() {
        let dir = std::env::temp_dir().join(format!("vouy-up-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.join("b.bin"), [0xff, 0xfe, 0]).unwrap();
        let file = |name: &str, mime: &str| Attached { name: name.into(), mime: mime.into(), path: dir.join(name), size: 12 };
        assert!(!needs_upload(&file("a.rs", "text/plain"), false));
        assert!(needs_upload(&file("a.rs", "text/plain"), true));
        assert!(needs_upload(&file("b.bin", "application/octet-stream"), false));
        assert!(needs_upload(&file("p.png", "image/png"), false));
        assert!(needs_upload(&file("p.heic", "image/heic"), false) && !sendable(&file("p.heic", "image/heic")) && !sendable(&file("p.svg", "image/svg+xml")));
        assert!(sendable(&file("p.webp", "image/webp")));
        assert!(!needs_upload(&Attached { mime: REMOTE.into(), ..file("c.rs", "") }, true));
        let mut t = "look".to_string();
        mention(&mut t, "/work/site/.vouy/uploads/p.png");
        assert_eq!(t, "look @/work/site/.vouy/uploads/p.png");
        assert_eq!(progress(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_server_upload_answers_read_right() {
        let part: serde_json::Value = serde_json::from_str(r#"{"upload":"1cce4d44fa0822ad752de52fe1b6dbbe","got":1048576,"size":1500000,"done":false,"path":null}"#).unwrap();
        assert_eq!(step(0, 524_288, &part), Step::More(1_048_576, json!("1cce4d44fa0822ad752de52fe1b6dbbe")));
        let done: serde_json::Value = serde_json::from_str(r#"{"upload":"1cce4d44fa0822ad752de52fe1b6dbbe","got":1500000,"size":1500000,"done":true,"path":"/work/aurora/.vouy/uploads/photo.heic","name":"photo.heic"}"#).unwrap();
        assert_eq!(step(1_048_576, 1_500_000, &done), Step::Done(Some("/work/aurora/.vouy/uploads/photo.heic".into())));
        let behind: serde_json::Value = serde_json::from_str(r#"{"upload":"94461c7ee69e8a12aa55dbbff1edf0aa","got":0,"size":3,"done":false,"path":null}"#).unwrap();
        assert_eq!(step(0, 3, &behind), Step::Stuck);
    }

    #[test]
    fn remote_files_become_mentions() {
        let d = Draft {
            text: "look at this ".into(),
            files: vec![Attached { name: "save.rs".into(), mime: REMOTE.into(), path: "/work/aurora/tests/save.rs".into(), size: 1 }],
            ..Default::default()
        };
        assert_eq!(plain(&d), "look at this @/work/aurora/tests/save.rs");
    }
}
