use crate::app::{Attached, Draft};
use crate::core::{Pick, Picture};
use crate::view::OptionView;

use super::compose::{Models, pick};

pub const REMOTE: &str = "vouy/remote";
const MOST_PICTURE: u64 = 8 * 1024 * 1024;
const MOST_TEXT: u64 = 200 * 1024;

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
    if f.picture() {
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

pub async fn prepare(d: Draft) -> Result<Ready, String> {
    let job = tokio::task::spawn_blocking(move || {
        let mut text = plain(&d);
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
    fn remote_files_become_mentions() {
        let d = Draft {
            text: "look at this ".into(),
            files: vec![Attached { name: "save.rs".into(), mime: REMOTE.into(), path: "/work/aurora/tests/save.rs".into(), size: 1 }],
            ..Default::default()
        };
        assert_eq!(plain(&d), "look at this @/work/aurora/tests/save.rs");
    }
}
