use std::time::Duration;

use serde_json::{Value, json};

use super::super::knows::{engine, now, output_within, words};
use super::super::Place;

const DAY: i64 = 86_400;

pub fn limits(at: &Place) -> Value {
    let mut c = engine(at, &at.work);
    c.args(["usage", "--json", "--period", "today"]);
    let got = output_within(c, Duration::from_secs(25)).ok().flatten().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).unwrap_or(Value::Null);
    json!({"items": rows(&got, now() as i64)})
}

fn window(seconds: i64) -> String {
    match seconds {
        s if s <= 0 => "Limit".into(),
        s if s < DAY => format!("{}-hour window", (s + 1800) / 3600),
        s if s % DAY == 0 => format!("{}-day window", s / DAY),
        s => format!("{}-hour window", (s + 1800) / 3600),
    }
}

fn period(name: &str) -> &'static str {
    match name {
        "daily" => "Today",
        "weekly" => "This week",
        "monthly" => "This month",
        _ => "Limit",
    }
}

fn secs(ms: &Value) -> Value {
    ms.as_i64().filter(|m| *m > 0).map_or(Value::Null, |m| json!(m / 1000))
}

fn share(pct: &Value) -> Option<f64> {
    pct.as_f64().filter(|p| p.is_finite()).map(|p| (p / 100.).clamp(0., 1.))
}

fn civil(days: i64) -> (i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m)
}

fn first_of(y: i64, m: i64) -> i64 {
    let (y, m) = if m > 12 { (y + 1, 1) } else { (y, m) };
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) * DAY
}

fn budget_reset(name: &str, now: i64) -> Value {
    match name {
        "daily" => json!((now.div_euclid(DAY) + 1) * DAY),
        "monthly" => {
            let (y, m) = civil(now.div_euclid(DAY));
            json!(first_of(y, m + 1))
        }
        _ => Value::Null,
    }
}

pub fn rows(v: &Value, now: i64) -> Vec<Value> {
    let mut out = Vec::new();
    if v["status"] != "ready" {
        return out;
    }
    for limit in v["codex"]["limits"].as_array().into_iter().flatten() {
        let name = limit["name"].as_str().unwrap_or("codex");
        let title = if name == "codex" || name.is_empty() { "ChatGPT".to_string() } else { format!("ChatGPT, {}", words(name).to_lowercase()) };
        for w in [&limit["primary"], &limit["secondary"]] {
            let Some(used) = share(&w["used_percent"]) else { continue };
            let used = if limit["reached"] == true { 1. } else { used };
            out.push(json!({"title": title, "icon": "openai", "used": used, "window": window(w["window_seconds"].as_i64().unwrap_or(0)), "resets": secs(&w["resets_at_ms"])}));
        }
    }
    let g = &v["grok"];
    if let Some(used) = share(&g["used_percent"]) {
        out.push(json!({"title": "Grok", "icon": "grok", "used": used, "window": period(g["period"].as_str().unwrap_or_default()), "resets": secs(&g["resets_at_ms"])}));
    }
    let b = &v["budget"];
    if let (Some(limit), Some(spent)) = (b["limit"].as_f64().filter(|l| *l > 0.), b["spent"].as_f64()) {
        let name = b["period"].as_str().unwrap_or_default();
        out.push(json!({"title": "AI Gateway budget", "icon": "vercel", "used": (spent / limit).clamp(0., 1.), "window": period(name), "resets": budget_reset(name, now)}));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_limits_become_rows() {
        let now = 1_767_200_460;
        assert!(rows(&json!({"status": "unavailable", "reason": "no_gateway_sign_in", "codex": null, "grok": null, "budget": null}), now).is_empty());
        let codex = json!({"status": "ready", "budget": null, "grok": null, "codex": {"plan": "plus", "limits": [
            {"name": "codex", "reached": false, "primary": {"used_percent": 62, "window_seconds": 18000, "resets_at_ms": 1_767_250_000_000i64}, "secondary": {"used_percent": 18.5, "window_seconds": 604_800, "resets_at_ms": null}},
            {"name": "code_review", "reached": true, "primary": {"used_percent": 99, "window_seconds": 604_800}}
        ]}});
        let r = rows(&codex, now);
        assert_eq!(r.len(), 3);
        assert_eq!((r[0]["title"].as_str(), r[0]["used"].as_f64(), r[0]["window"].as_str(), r[0]["resets"].as_i64()), (Some("ChatGPT"), Some(0.62), Some("5-hour window"), Some(1_767_250_000)));
        assert_eq!((r[1]["window"].as_str(), r[1]["resets"].is_null()), (Some("7-day window"), true));
        assert_eq!((r[2]["title"].as_str(), r[2]["used"].as_f64()), (Some("ChatGPT, code review"), Some(1.)));
        let grok = json!({"status": "ready", "grok": {"used_percent": 42.7, "period": "weekly", "resets_at_ms": 1_767_400_000_000i64}});
        assert_eq!(rows(&grok, now)[0]["window"], "This week");
        let gate = json!({"status": "ready", "budget": {"limit": 200.0, "spent": 50.0, "period": "monthly"}});
        let b = &rows(&gate, now)[0];
        assert_eq!((b["used"].as_f64(), b["resets"].as_i64()), (Some(0.25), Some(1_767_225_600)));
        assert_eq!(budget_reset("daily", now), json!(1_767_225_600));
        assert_eq!(first_of(2026, 3), 1_772_323_200);
    }
}
