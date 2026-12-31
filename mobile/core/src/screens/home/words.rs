use crate::core::{TaskRow, TaskState};

pub fn greeting(hour: i64) -> &'static str {
    match hour {
        4..12 => "Good morning",
        12..18 => "Good afternoon",
        _ => "Good evening",
    }
}

pub fn hello(hour: i64, name: Option<&str>) -> String {
    match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => format!("{}, {n}", greeting(hour)),
        None => greeting(hour).into(),
    }
}

pub fn waiting(n: usize) -> String {
    match n {
        1 => "1 task is waiting for you".into(),
        n => format!("{n} tasks are waiting for you"),
    }
}

pub fn silent(server: &str) -> String {
    format!("{server} isn't answering")
}

pub const LOST: &str = "Could not read your tasks";

pub fn working(n: usize) -> String {
    match n {
        0 => "Nothing needs you right now".into(),
        1 => "1 task is working".into(),
        n => format!("{n} tasks are working"),
    }
}

pub fn wants(r: &TaskRow) -> String {
    if r.more.question {
        return "Has a question for you".into();
    }
    match r.detail.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => format!("Wants to run {}", d.split_whitespace().take(2).collect::<Vec<_>>().join(" ")),
        None => "Needs your answer".into(),
    }
}

pub fn short(name: &str) -> String {
    name.split_whitespace().next().unwrap_or(name).chars().take(14).collect()
}

pub fn provider(id: Option<&str>) -> Option<&'static str> {
    let id = id?.to_lowercase();
    Some(match id.as_str() {
        "claude" | "anthropic" => "Anthropic",
        "codex" | "openai" | "chatgpt" => "OpenAI",
        "gemini" | "google" => "Google",
        "grok" | "xai" => "xAI",
        "copilot" | "github" => "GitHub",
        "openrouter" => "OpenRouter",
        "deepseek" => "DeepSeek",
        "local" | "ollama" => "This server",
        _ => return None,
    })
}

pub fn providers(raw: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for piece in raw.unwrap_or_default().split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let name = provider(Some(piece)).map_or_else(|| piece.to_string(), str::to_string);
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

pub fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub fn tokens(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..1_000_000 => format!("{} K", n / 1000),
        _ => {
            let m = n as f64 / 1_000_000.;
            if m < 10. { format!("{m:.1} M") } else { format!("{} M", m.round()) }
        }
    }
}

pub fn open_first(rows: &mut [TaskRow]) {
    rows.sort_by_key(|r| (r.state != TaskState::Waiting, std::cmp::Reverse(r.updated)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::RowMore;

    #[test]
    fn every_provider_is_named() {
        assert_eq!(providers(Some("Anthropic, OpenAI, api.together.xyz")), ["Anthropic", "OpenAI", "api.together.xyz"]);
        assert_eq!(providers(Some("claude")), ["Anthropic"]);
        assert!(providers(None).is_empty());
        assert_eq!(and_list(&providers(Some("anthropic, openai, google"))), "Anthropic, OpenAI and Google");
    }

    fn row(detail: Option<&str>, question: bool) -> TaskRow {
        TaskRow {
            id: "s/1".into(),
            server: "s".into(),
            title: "Release".into(),
            cwd: "/work/aurora".into(),
            project: "aurora".into(),
            state: TaskState::Waiting,
            detail: detail.map(str::to_string),
            updated: Some(1),
            more: RowMore { question, ..RowMore::default() },
        }
    }

    #[test]
    fn greets_by_the_hour() {
        assert_eq!(hello(9, Some("Sam")), "Good morning, Sam");
        assert_eq!(hello(13, None), "Good afternoon");
        assert_eq!(hello(23, Some("  ")), "Good evening");
        assert_eq!(hello(2, Some("Noor")), "Good evening, Noor");
    }

    #[test]
    fn counts_read_well() {
        assert_eq!(waiting(1), "1 task is waiting for you");
        assert_eq!(waiting(2), "2 tasks are waiting for you");
        assert_eq!(working(0), "Nothing needs you right now");
        assert_eq!(tokens(4_200_000), "4.2 M");
        assert_eq!(tokens(12_600_000), "13 M");
        assert_eq!(tokens(5400), "5 K");
    }

    #[test]
    fn says_what_a_task_wants() {
        assert_eq!(wants(&row(Some("git push origin main"), false)), "Wants to run git push");
        assert_eq!(wants(&row(None, true)), "Has a question for you");
        assert_eq!(wants(&row(Some(" "), false)), "Needs your answer");
    }

    #[test]
    fn names_are_short() {
        assert_eq!(short("Office Mac mini"), "Office");
        assert_eq!(provider(Some("claude")), Some("Anthropic"));
        assert_eq!(provider(Some("mystery")), None);
    }
}
