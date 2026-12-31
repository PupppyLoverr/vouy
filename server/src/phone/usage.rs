use std::collections::HashMap;
use std::io::BufRead;

use serde_json::{Value, json};

use super::knows::{admin, now, project_of, vouy};
use super::{Answer, Live, Place, helper, unknown};

#[path = "usage_limits.rs"]
mod limits;

const DAY: i64 = 86_400;
const MOST_DAYS: usize = 500;

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    if !admin(&at.who) {
        return Err("Only an admin can see what this server used.".into());
    }
    helper(at, &format!("usage.{verb}"), ask).await
}

pub fn answer(at: &Place, verb: &str, ask: &Value) -> Answer {
    match verb {
        "get" => Ok(get(at, ask)),
        "limits" => Ok(limits::limits(at)),
        _ => Err(unknown()),
    }
}

pub fn rate_per_m(provider: &str, model: &str) -> (f64, f64) {
    let p = provider.to_ascii_lowercase();
    let m = model.to_ascii_lowercase();
    if free(&p, &m) {
        return (0.0, 0.0);
    }
    if m.contains("opus") {
        (15.0, 75.0)
    } else if m.contains("sonnet") {
        (3.0, 15.0)
    } else if m.contains("haiku") {
        (0.8, 4.0)
    } else if m.contains("deepseek") {
        if m.contains("r1") || m.contains("reasoner") { (0.55, 2.19) } else { (0.27, 1.10) }
    } else if m.contains("grok") {
        if m.contains("mini") || m.contains("fast") { (0.30, 0.50) } else { (3.0, 15.0) }
    } else if m.contains("gemini") {
        if m.contains("flash") || m.contains("lite") { (0.15, 0.60) } else { (1.25, 10.0) }
    } else if m.contains("kimi") || m.contains("moonshot") {
        (0.60, 2.50)
    } else if m.contains("gpt-") || m.contains("codex") || m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4") {
        if m.contains("mini") || m.contains("nano") { (0.25, 1.0) } else { (2.5, 10.0) }
    } else {
        (0.50, 1.50)
    }
}

fn free(p: &str, m: &str) -> bool {
    matches!(p, "ollama" | "ollama-local" | "lmstudio" | "lm-studio" | "llama-cpp" | "vllm" | "jan" | "apple" | "apple-intelligence" | "local") || p.starts_with("ollama") || m.ends_with(":free") || m.contains("apple")
}

fn cost_of(provider: &str, model: &str, input: u64, cache_read: u64, output: u64) -> f64 {
    let (ri, ro) = rate_per_m(provider, model);
    let uncached = input.saturating_sub(cache_read);
    (uncached as f64 * ri + cache_read as f64 * (ri * 0.10) + output as f64 * ro) / 1_000_000.0
}

pub fn title(model: &str) -> String {
    let m = model.rsplit('/').next().unwrap_or(model);
    let m = m.strip_prefix("claude-").unwrap_or(m);
    let num = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.');
    let mut bits: Vec<String> = Vec::new();
    for piece in m.split(['-', '_', ' ']).filter(|p| !p.is_empty()) {
        let at = piece.find(|c: char| c.is_ascii_digit()).filter(|&i| i > 0 && piece[..i].chars().all(|c| c.is_ascii_alphabetic()));
        let parts = at.map_or_else(|| vec![piece], |i| vec![&piece[..i], &piece[i..]]);
        for b in parts {
            match bits.last_mut() {
                Some(last) if num(b) && b.len() <= 2 && num(last) => {
                    last.push('.');
                    last.push_str(b);
                }
                _ => bits.push(b.to_string()),
            }
        }
    }
    let mut words: Vec<String> = Vec::new();
    let mut i = 0;
    while i < bits.len() {
        if bits[i].eq_ignore_ascii_case("gpt") && bits.get(i + 1).is_some_and(|n| num(n)) {
            words.push(format!("GPT-{}", bits[i + 1]));
            i += 2;
            continue;
        }
        let mut c = bits[i].chars();
        words.push(c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default());
        i += 1;
    }
    words.join(" ")
}

#[derive(Default)]
struct Model {
    tokens: u64,
    cost: f64,
}

struct Tally {
    from: i64,
    tz: i64,
    days: HashMap<i64, (u64, f64)>,
    models: HashMap<(String, String), Model>,
    projects: HashMap<String, Model>,
    project: Option<String>,
    input: u64,
    output: u64,
    cost: f64,
    calls: u64,
    tasks: u64,
}

impl Tally {
    fn add(&mut self, d: &Value) -> bool {
        if d["purpose"].as_str().is_some_and(|p| p != "turn") || d["outcome"].as_str() == Some("failed") {
            return false;
        }
        let at = d["at_ms"].as_i64().unwrap_or(0) / 1000;
        if at < self.from {
            return false;
        }
        let input = d["input_tokens"].as_u64().unwrap_or(0);
        let cache = d["cache_read_tokens"].as_u64().unwrap_or(0);
        let output = d["output_tokens"].as_u64().unwrap_or(0);
        let provider = d["provider"].as_str().unwrap_or("unknown");
        let model = d["served_model"].as_str().or(d["model"].as_str()).unwrap_or("unknown");
        let model = model.strip_prefix(&format!("{provider}/")).unwrap_or(model);
        let cost = d["cost_usd"].as_f64().unwrap_or_else(|| cost_of(provider, model, input, cache, output));
        let m = self.models.entry((provider.to_string(), model.to_string())).or_default();
        m.tokens += input + output;
        m.cost += cost;
        if let Some(name) = &self.project {
            let p = self.projects.entry(name.clone()).or_default();
            p.tokens += input + output;
            p.cost += cost;
        }
        self.input += input;
        self.output += output;
        self.cost += cost;
        self.calls += 1;
        if at > 0 {
            let day = (at + self.tz).div_euclid(DAY) * DAY - self.tz;
            let slot = self.days.entry(day).or_default();
            slot.0 += input + output;
            slot.1 += cost;
        }
        true
    }
}

fn round(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn get(at: &Place, ask: &Value) -> Value {
    let range = match ask["range"].as_str() {
        Some("30d") => "30d",
        Some("all") => "all",
        _ => "7d",
    };
    let tz = ask["tz"].as_i64().unwrap_or(0).clamp(-14 * 60, 14 * 60) * 60;
    let today = (now() as i64 + tz).div_euclid(DAY) * DAY - tz;
    let span = match range {
        "30d" => Some(30),
        "all" => None,
        _ => Some(7),
    };
    let from = span.map_or(0, |n| today - (n - 1) * DAY);
    let mut t = Tally { from, tz, days: HashMap::new(), models: HashMap::new(), projects: HashMap::new(), project: None, input: 0, output: 0, cost: 0.0, calls: 0, tasks: 0 };
    let root = vouy(at).join("sessions/v2");
    let places = places(at, &root);
    for entry in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        t.project = entry.file_name().to_str().and_then(|id| places.get(id)).cloned();
        let Ok(file) = std::fs::File::open(entry.path().join("log.jsonl")) else { continue };
        let changed = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(i64::MAX, |d| d.as_secs() as i64);
        if changed + DAY < from {
            continue;
        }
        let mut used = false;
        for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
            if !line.contains("\"model_call\"") {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                used |= t.add(&v["data"]);
            }
        }
        t.tasks += used as u64;
    }
    let first = span.map_or_else(|| t.days.keys().min().copied().unwrap_or(today), |_| from);
    let count = ((today - first) / DAY + 1).max(1) as usize;
    let cut = count > MOST_DAYS;
    let start = if cut { today - (MOST_DAYS as i64 - 1) * DAY } else { first };
    let days: Vec<Value> = (0..count.min(MOST_DAYS) as i64).map(|i| {
        let day = start + i * DAY;
        let (tokens, cost) = t.days.get(&day).copied().unwrap_or_default();
        json!({"day": day, "tokens": tokens, "cost": round(cost)})
    }).collect();
    let top = days.iter().enumerate().max_by_key(|(i, d)| (d["tokens"].as_u64().unwrap_or(0), *i)).map_or(0, |(i, _)| i);
    let mut models: Vec<((String, String), Model)> = t.models.into_iter().collect();
    models.sort_by(|a, b| b.1.tokens.cmp(&a.1.tokens).then(a.0.cmp(&b.0)));
    let models: Vec<Value> = models.into_iter().map(|((provider, name), m)| json!({"model": name, "title": title(&name), "provider": provider, "tokens": m.tokens, "cost": round(m.cost), "free": free(&provider.to_ascii_lowercase(), &name.to_ascii_lowercase())})).collect();
    let mut projects: Vec<(String, Model)> = t.projects.into_iter().filter(|(_, m)| m.tokens > 0).collect();
    projects.sort_by(|a, b| b.1.tokens.cmp(&a.1.tokens).then(a.0.cmp(&b.0)));
    projects.truncate(super::knows::ROWS);
    let projects: Vec<Value> = projects.into_iter().map(|(project, m)| json!({"project": project, "tokens": m.tokens, "cost": round(m.cost)})).collect();
    json!({"range": range, "tokens": t.input + t.output, "input": t.input, "output": t.output, "cost": round(t.cost), "calls": t.calls, "tasks": t.tasks, "days": days, "top": top, "models": models, "projects": projects, "cut": cut})
}

fn places(at: &Place, root: &std::path::Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(file) = std::fs::File::open(root.join("index.jsonl")) else { return out };
    for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let (Some(id), Some(cwd)) = (v["id"].as_str(), v["workspace"].as_str()) else { continue };
        if cwd.is_empty() || cwd.contains("/.vouy/internal") {
            continue;
        }
        let name = project_of(at, cwd).unwrap_or_else(|| cwd.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string());
        if !name.is_empty() {
            out.insert(id.to_string(), name);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::knows::tests::place;
    use super::*;

    fn call(at_s: i64, provider: &str, model: &str, input: u64, output: u64, extra: Value) -> String {
        let mut d = json!({"at_ms": at_s * 1000, "purpose": "turn", "outcome": "completed", "provider": provider, "model": model, "input_tokens": input, "output_tokens": output});
        if let (Some(o), Some(e)) = (d.as_object_mut(), extra.as_object()) {
            o.extend(e.clone());
        }
        json!({"kind": "item", "type": "model_call", "data": d}).to_string()
    }

    #[test]
    fn counts_like_the_desktop() {
        let at = place("usage");
        let now = now() as i64;
        let dir = vouy(&at).join("sessions/v2/s1");
        std::fs::create_dir_all(&dir).unwrap();
        let lines = [
            call(now - 60, "anthropic", "claude-opus-5-5", 1_000_000, 100_000, json!({})),
            call(now - 2 * DAY, "openai", "openai/gpt-6", 500_000, 0, json!({"cost_usd": 2.0})),
            call(now - 3 * DAY, "ollama", "qwen3-coder", 300_000, 0, json!({})),
            call(now - 4 * DAY, "anthropic", "claude-sonnet-4", 1_000_000, 100_000, json!({"cache_read_tokens": 800_000})),
            call(now - 40 * DAY, "anthropic", "claude-opus-5-5", 10, 0, json!({})),
            call(now - 60, "anthropic", "claude-opus-5-5", 999, 0, json!({"outcome": "failed"})),
            call(now - 60, "anthropic", "claude-opus-5-5", 999, 0, json!({"purpose": "title"})),
            call(now - 120, "ollama", "gpt-6", 1000, 0, json!({})),
            "not json".into(),
        ];
        std::fs::write(dir.join("log.jsonl"), lines.join("\n")).unwrap();
        let aurora = at.work.join("aurora").to_string_lossy().to_string();
        std::fs::write(vouy(&at).join("sessions/v2/index.jsonl"), format!("{}\n", json!({"id": "s1", "workspace": aurora}))).unwrap();
        let week = get(&at, &json!({"range": "7d", "tz": 0}));
        assert_eq!(week["projects"].as_array().map(Vec::len), Some(1));
        assert_eq!((week["projects"][0]["project"].as_str(), week["projects"][0]["tokens"].as_u64()), (Some("aurora"), week["tokens"].as_u64()));
        assert_eq!(week["days"].as_array().unwrap().len(), 7);
        assert_eq!(week["tokens"], 1_100_000 + 500_000 + 300_000 + 1_100_000 + 1000);
        assert_eq!(week["top"], 6);
        assert_eq!(week["models"][0]["title"], "Opus 5.5");
        assert!((week["models"][0]["cost"].as_f64().unwrap() - 22.5).abs() < 1e-6);
        let sonnet = week["models"].as_array().unwrap().iter().find(|m| m["model"] == "claude-sonnet-4").unwrap();
        assert!((sonnet["cost"].as_f64().unwrap() - 2.34).abs() < 1e-6);
        let qwen = week["models"].as_array().unwrap().iter().find(|m| m["model"] == "qwen3-coder").unwrap();
        assert_eq!((qwen["free"].as_bool(), qwen["title"].as_str()), (Some(true), Some("Qwen 3 Coder")));
        assert!(week["models"].as_array().unwrap().iter().any(|m| m["model"] == "gpt-6" && m["provider"] == "openai" && m["title"] == "GPT-6" && m["cost"] == 2.0 && m["free"] == false));
        assert!(week["models"].as_array().unwrap().iter().any(|m| m["model"] == "gpt-6" && m["provider"] == "ollama" && m["free"] == true && m["tokens"] == 1000));
        assert_eq!(get(&at, &json!({"range": "30d"}))["days"].as_array().unwrap().len(), 30);
        let all = get(&at, &json!({"range": "all", "tz": -480}));
        assert_eq!(all["days"].as_array().unwrap().len(), 41);
        assert_eq!(all["tasks"], 1);
        let first = all["days"][0]["day"].as_i64().unwrap();
        assert_eq!((first - 480 * 60).rem_euclid(DAY), 0);
        let old = vouy(&at).join("sessions/v2/old");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("log.jsonl"), call(now - 60 * DAY, "anthropic", "claude-opus-5-5", 7, 0, json!({}))).unwrap();
        let back = std::time::SystemTime::now() - std::time::Duration::from_secs(59 * DAY as u64);
        std::fs::File::options().write(true).open(old.join("log.jsonl")).unwrap().set_modified(back).unwrap();
        assert_eq!(get(&at, &json!({"range": "7d"}))["tokens"], week["tokens"]);
        assert_eq!(get(&at, &json!({"range": "all"}))["tasks"], 2);
    }

    #[test]
    fn model_names_read_well() {
        assert_eq!(title("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(title("anthropic/claude-sonnet-4"), "Sonnet 4");
        assert_eq!(title("gpt-6"), "GPT-6");
        assert_eq!(title("gpt-5-mini"), "GPT-5 Mini");
        assert_eq!(title("qwen3-coder"), "Qwen 3 Coder");
        assert_eq!(title("fake-1"), "Fake 1");
    }
}
