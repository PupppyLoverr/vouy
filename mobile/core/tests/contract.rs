use std::fs;
use std::path::{Path, PathBuf};

const AREAS: [&str; 19] = [
    "accounts", "crew", "files", "flock", "git", "imports", "knows", "machine", "pet", "prefs", "push", "sessions", "sims", "sites", "studio", "team", "texts",
    "tides", "usage",
];

fn top() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn code(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut all = Vec::new();
    files(dir, &mut all);
    all.into_iter().map(|p| {
        let text = fs::read_to_string(&p).unwrap_or_default();
        let text = text.split("#[cfg(test)]").next().unwrap_or_default().to_string();
        (p, text)
    }).collect()
}

fn quoted(text: &str) -> Vec<String> {
    text.split('"').skip(1).step_by(2).map(str::to_string).collect()
}

fn ops(text: &str) -> Vec<(String, String)> {
    quoted(text)
        .into_iter()
        .filter_map(|q| {
            let (area, verb) = q.split_once('.')?;
            (AREAS.contains(&area) && !verb.is_empty() && verb.chars().all(|c| c.is_ascii_lowercase() || c == '_')).then(|| (area.to_string(), verb.to_string()))
        })
        .collect()
}

#[test]
fn every_op_the_phone_sends_is_written_down_and_answered() {
    let doc = fs::read_to_string(top().join("docs/phone-api.md")).expect("the contract");
    let server = code(&top().join("server/src/phone"));
    let mut sent: Vec<(String, String)> = code(&top().join("mobile/core/src")).iter().filter(|(p, _)| !p.ends_with("demo.rs")).flat_map(|(_, t)| ops(t)).collect();
    sent.sort();
    sent.dedup();
    assert!(sent.len() > 150, "only {} ops found", sent.len());
    let mut bad = Vec::new();
    for (area, verb) in &sent {
        if !doc.contains(&format!("{area}.{verb}")) {
            bad.push(format!("{area}.{verb} is not in docs/phone-api.md"));
        }
        let mine = server.iter().filter(|(p, _)| {
            let name = p.strip_prefix(top().join("server/src/phone")).map(|r| r.display().to_string()).unwrap_or_default();
            name == format!("{area}.rs") || name.starts_with(&format!("{area}_")) || name.starts_with(&format!("{area}/"))
        });
        if !mine.flat_map(|(_, t)| quoted(t)).any(|q| q == *verb) {
            bad.push(format!("{area}.{verb} has no answer in server/src/phone/{area}*"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn every_refusal_in_the_contract_is_one_the_server_gives() {
    let doc = fs::read_to_string(top().join("docs/phone-api.md")).expect("the contract");
    let server: String = code(&top().join("server/src")).into_iter().map(|(_, t)| t).collect();
    let mut said = Vec::new();
    for line in doc.lines() {
        for (at, _) in line.match_indices("\"error\": \"") {
            let rest = &line[at + 10..];
            if let Some(end) = rest.find('"') {
                said.push(rest[..end].to_string());
            }
        }
        for (at, _) in line.match_indices("error `\"") {
            let rest = &line[at + 8..];
            if let Some(end) = rest.find("\"`") {
                said.push(rest[..end].to_string());
            }
        }
    }
    said.retain(|s| s.len() > 8 && s.starts_with(|c: char| c.is_ascii_uppercase()) && !s.contains('<') && s != "One plain sentence.");
    assert!(said.len() > 12, "only {} refusals found", said.len());
    let missing: Vec<&String> = said.iter().filter(|s| !server.contains(s.as_str()) && !server.contains(&s.replace('"', "\\\""))).collect();
    assert!(missing.is_empty(), "{missing:#?}");
}
