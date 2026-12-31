const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
pub const DAY: i64 = 24 * HOUR;
const DAY_NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const DAY_WORDS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    Every(i64),
    Daily(u16),
    Days(Vec<u8>, u16),
}

fn clock(raw: &str) -> Option<u16> {
    let (h, m) = raw.trim().split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

fn every(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let unit = raw.chars().last()?;
    let digits = &raw[..raw.len() - unit.len_utf8()];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: i64 = digits.parse().ok()?;
    let ms = n.checked_mul(match unit {
        's' => 1000,
        'm' => MIN,
        'h' => HOUR,
        'd' => DAY,
        _ => return None,
    })?;
    (30_000..=30 * DAY).contains(&ms).then_some(ms)
}

impl When {
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if !raw.contains(':') {
            return every(raw).map(When::Every);
        }
        let (head, time) = raw.rsplit_once(' ').unwrap_or(("daily", raw));
        let minute = clock(time)?;
        match head.trim() {
            "daily" | "" => Some(When::Daily(minute)),
            "weekdays" => Some(When::Days(vec![1, 2, 3, 4, 5], minute)),
            list => {
                let mut days: Vec<u8> = list.split(',').map(|d| DAY_NAMES.iter().position(|n| *n == d.trim()).map(|i| i as u8 + 1)).collect::<Option<_>>()?;
                days.sort_unstable();
                days.dedup();
                (!days.is_empty()).then_some(When::Days(days, minute))
            }
        }
    }

    pub fn engine_knows(&self) -> bool {
        !matches!(self, When::Days(..))
    }

    pub fn text(&self) -> String {
        match self {
            When::Every(ms) if ms % DAY == 0 => format!("{}d", ms / DAY),
            When::Every(ms) if ms % HOUR == 0 => format!("{}h", ms / HOUR),
            When::Every(ms) if ms % MIN == 0 => format!("{}m", ms / MIN),
            When::Every(ms) => format!("{}s", ms / 1000),
            When::Daily(m) => format!("daily {}", hhmm(*m)),
            When::Days(d, m) if *d == [1, 2, 3, 4, 5] => format!("weekdays {}", hhmm(*m)),
            When::Days(d, m) => format!("{} {}", d.iter().map(|d| DAY_NAMES[(*d as usize - 1) % 7]).collect::<Vec<_>>().join(","), hhmm(*m)),
        }
    }

    pub fn words(&self) -> String {
        match self {
            When::Every(ms) => {
                let (n, unit) = if ms % DAY == 0 { (ms / DAY, "day") } else if ms % HOUR == 0 { (ms / HOUR, "hour") } else if ms % MIN == 0 { (ms / MIN, "minute") } else { (ms / 1000, "second") };
                if n == 1 { format!("Every {unit}") } else { format!("Every {n} {unit}s") }
            }
            When::Daily(m) => format!("Every day at {}", shown(*m)),
            When::Days(d, m) if *d == [1, 2, 3, 4, 5] => format!("Weekdays at {}", shown(*m)),
            When::Days(d, m) if *d == [6, 7] => format!("Weekends at {}", shown(*m)),
            When::Days(d, m) => {
                let names: Vec<&str> = d.iter().map(|d| DAY_WORDS[(*d as usize - 1) % 7]).collect();
                let list = match names.split_last() {
                    Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
                    _ => names.join(""),
                };
                format!("{list} at {}", shown(*m))
            }
        }
    }

    pub fn phone(&self) -> (&'static str, String, Vec<u8>, i64) {
        match self {
            When::Every(ms) => ("every", String::new(), vec![], ms / 1000),
            When::Daily(m) => ("daily", hhmm(*m), vec![], 0),
            When::Days(d, m) if *d == [1, 2, 3, 4, 5] => ("weekdays", hhmm(*m), vec![], 0),
            When::Days(d, m) => ("days", hhmm(*m), d.clone(), 0),
        }
    }

    pub fn from_phone(repeat: &str, at: &str, days: &[u8], every_s: i64) -> Result<Self, String> {
        let minute = || clock(if at.trim().is_empty() { "09:00" } else { at }).ok_or("The time must look like 09:00.");
        match repeat {
            "every" => {
                let ms = every_s.saturating_mul(1000);
                if !(MIN..=30 * DAY).contains(&ms) {
                    return Err("Every must be between 1 minute and 30 days.".into());
                }
                Ok(When::Every(ms))
            }
            "weekdays" => Ok(When::Days(vec![1, 2, 3, 4, 5], minute()?)),
            "days" => {
                let mut d: Vec<u8> = days.iter().copied().filter(|d| (1..=7).contains(d)).collect();
                d.sort_unstable();
                d.dedup();
                if d.is_empty() {
                    return Err("Pick at least one day.".into());
                }
                Ok(if d.len() == 7 { When::Daily(minute()?) } else { When::Days(d, minute()?) })
            }
            "daily" | "" => Ok(When::Daily(minute()?)),
            _ => Err("Repeat must be daily, weekdays, days or every.".into()),
        }
    }

    pub fn first(&self, now: i64, offset_s: i64) -> i64 {
        match self {
            When::Every(ms) => now + ms,
            When::Daily(m) => next_on(now, *m, &[1, 2, 3, 4, 5, 6, 7], offset_s),
            When::Days(d, m) => next_on(now, *m, d, offset_s),
        }
    }

    pub fn after(&self, now: i64, current: i64, offset_s: i64) -> i64 {
        match self {
            When::Every(ms) => {
                let step = (*ms).max(1);
                if now >= current || current - now > step { now + step } else { current }
            }
            _ => self.first(now, offset_s),
        }
    }
}

pub fn hhmm(m: u16) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

fn shown(m: u16) -> String {
    format!("{}:{:02}", m / 60, m % 60)
}

fn next_on(now: i64, minute: u16, days: &[u8], offset_s: i64) -> i64 {
    let local = now + offset_s * 1000;
    let midnight = local - local.rem_euclid(DAY);
    for add in 0..8 {
        let day = midnight + add * DAY;
        let weekday = ((day.div_euclid(DAY) + 3).rem_euclid(7) + 1) as u8;
        let at = day + minute as i64 * MIN;
        if at > local && days.contains(&weekday) {
            return at - offset_s * 1000;
        }
    }
    now + DAY
}

pub fn offset() -> i64 {
    let out = std::process::Command::new("date").arg("+%z").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
    out.ok().and_then(|o| zone(String::from_utf8_lossy(&o.stdout).trim())).unwrap_or(0)
}

fn zone(z: &str) -> Option<i64> {
    let (sign, rest) = match z.as_bytes().first()? {
        b'+' => (1, &z[1..]),
        b'-' => (-1, &z[1..]),
        _ => return None,
    };
    if rest.len() != 4 || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(sign * (rest[..2].parse::<i64>().ok()? * 3600 + rest[2..].parse::<i64>().ok()? * 60))
}

pub struct Heard {
    pub when: When,
    pub prompt: String,
}

fn number(w: &str) -> Option<i64> {
    match w {
        "a" | "an" | "one" | "every" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        "twelve" => Some(12),
        _ => w.parse().ok().filter(|n| *n > 0),
    }
}

fn time_word(w: &str, next: Option<&str>) -> Option<(u16, bool)> {
    let w = w.trim_end_matches([',', '.']);
    let (body, mut half) = match w.strip_suffix("am").or_else(|| w.strip_suffix("a.m")) {
        Some(b) => (b, Some(false)),
        None => match w.strip_suffix("pm").or_else(|| w.strip_suffix("p.m")) {
            Some(b) => (b, Some(true)),
            None => (w, None),
        },
    };
    let mut used = false;
    if half.is_none() {
        match next.map(|n| n.trim_end_matches([',', '.'])) {
            Some("am" | "a.m" | "a.m.") => (half, used) = (Some(false), true),
            Some("pm" | "p.m" | "p.m.") => (half, used) = (Some(true), true),
            _ => {}
        }
    }
    let body = body.replace('.', ":");
    let (h, m) = match body.split_once(':') {
        Some((h, m)) => (h.parse::<u16>().ok()?, m.parse::<u16>().ok().filter(|m| *m < 60 && !m.to_string().is_empty())?),
        None => (body.parse::<u16>().ok()?, 0),
    };
    let h = match half {
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        _ => h,
    };
    (h < 24).then_some((h * 60 + m, used))
}

pub fn understand(text: &str) -> Result<Heard, String> {
    let words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase().trim_matches([',', '!', '?']).to_string()).collect();
    let mut gone = vec![false; words.len()];
    let mut minute: Option<u16> = None;
    let mut days: Vec<u8> = vec![];
    let mut repeat_every: Option<i64> = None;
    let mut daily = false;
    let mut i = 0;
    while i < low.len() {
        let w = low[i].as_str();
        let next = low.get(i + 1).map(String::as_str);
        let take = |gone: &mut Vec<bool>, from: usize, n: usize| (from..(from + n).min(gone.len())).for_each(|k| gone[k] = true);
        let day_of = |w: &str| DAY_NAMES.iter().position(|d| w.trim_end_matches('s').starts_with(d) && w.len() >= 3).map(|p| p as u8 + 1);
        if matches!(w, "weekday" | "weekdays") {
            days.extend([1, 2, 3, 4, 5]);
            take(&mut gone, i, 1);
            if i > 0 && matches!(low[i - 1].as_str(), "every" | "on" | "each") {
                gone[i - 1] = true;
            }
        } else if matches!(w, "weekend" | "weekends") {
            days.extend([6, 7]);
            take(&mut gone, i, 1);
            if i > 0 && matches!(low[i - 1].as_str(), "every" | "on" | "each") {
                gone[i - 1] = true;
            }
        } else if let Some(d) = day_of(w) {
            days.push(d);
            take(&mut gone, i, 1);
            if i > 0 && matches!(low[i - 1].as_str(), "every" | "on" | "each" | "and") {
                gone[i - 1] = true;
            }
        } else if w == "daily" || (matches!(w, "every" | "each") && matches!(next, Some("day"))) {
            daily = true;
            take(&mut gone, i, if w == "daily" { 1 } else { 2 });
        } else if matches!(w, "every" | "each") && matches!(next, Some("morning" | "evening" | "night")) {
            daily = true;
            minute.get_or_insert(match next { Some("morning") => 8 * 60, Some("evening") => 18 * 60, _ => 21 * 60 });
            take(&mut gone, i, 2);
        } else if w == "every" && next.is_some() {
            let (unit_at, n) = match next.and_then(number).filter(|_| !matches!(next, Some("a" | "an" | "one" | "every"))) {
                Some(n) => (i + 2, n),
                None => (i + 1, 1),
            };
            let unit = low.get(unit_at).map(|u| u.trim_end_matches('s')).unwrap_or_default();
            let ms = match unit {
                "minute" | "min" => Some(n * MIN),
                "hour" | "hr" => Some(n * HOUR),
                "day" => Some(n * DAY),
                _ => None,
            };
            if let Some(ms) = ms {
                repeat_every = Some(ms);
                take(&mut gone, i, unit_at - i + 1);
            }
        } else if w == "hourly" {
            repeat_every = Some(HOUR);
            take(&mut gone, i, 1);
        } else if w == "at" && let Some((m, used)) = next.and_then(|n| time_word(n, low.get(i + 2).map(String::as_str))) {
            minute = Some(m);
            take(&mut gone, i, 2 + used as usize);
        } else if minute.is_none() && (w.contains(':') || w.ends_with("am") || w.ends_with("pm")) && let Some((m, used)) = time_word(w, next) {
            minute = Some(m);
            take(&mut gone, i, 1 + used as usize);
        }
        i += 1;
    }
    let prompt: Vec<&str> = words.iter().zip(&gone).filter(|(_, g)| !**g).map(|(w, _)| w.as_str()).collect();
    let prompt = prompt.join(" ").trim_matches([',', ' ', '.']).trim_start_matches("to ").trim().to_string();
    if prompt.is_empty() {
        return Err("A Tide needs something to do.".into());
    }
    let minute = minute.unwrap_or(9 * 60);
    days.sort_unstable();
    days.dedup();
    let when = match repeat_every {
        Some(ms) if (MIN..=30 * DAY).contains(&ms) => When::Every(ms),
        Some(_) => return Err("Every must be between 1 minute and 30 days.".into()),
        None if !days.is_empty() && days.len() < 7 && !daily => When::Days(days, minute),
        None => When::Daily(minute),
    };
    let mut chars = prompt.chars();
    let prompt = chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default();
    Ok(Heard { when, prompt })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_read_and_write_back() {
        for s in ["30m", "2h", "1d", "daily 08:00", "weekdays 09:00", "mon,wed,fri 09:00"] {
            assert_eq!(When::parse(s).unwrap().text(), s);
        }
        assert_eq!(When::parse("8:00"), Some(When::Daily(480)));
        assert_eq!(When::parse("60m").unwrap().text(), "1h");
        assert!(When::parse("soon").is_none() && When::parse("25:00").is_none() && When::parse("5s").is_none() && When::parse("xyz 09:00").is_none());
        assert!(!When::parse("weekdays 09:00").unwrap().engine_knows() && When::parse("daily 09:00").unwrap().engine_knows());
    }

    #[test]
    fn schedules_in_words() {
        assert_eq!(When::parse("daily 08:00").unwrap().words(), "Every day at 8:00");
        assert_eq!(When::parse("2h").unwrap().words(), "Every 2 hours");
        assert_eq!(When::parse("1h").unwrap().words(), "Every hour");
        assert_eq!(When::parse("weekdays 09:00").unwrap().words(), "Weekdays at 9:00");
        assert_eq!(When::parse("mon,wed,fri 09:30").unwrap().words(), "Mon, Wed and Fri at 9:30");
    }

    #[test]
    fn next_times_match_the_engine() {
        let h = HOUR;
        assert_eq!(When::Daily(480).first(0, 0), 8 * h);
        assert_eq!(When::Daily(480).first(8 * h, 0), DAY + 8 * h);
        assert_eq!(When::Daily(480).first(0, 2 * 3600), 6 * h);
        assert_eq!(When::Daily(480).first(0, -5 * 3600), 13 * h);
        assert_eq!(When::Every(30_000).after(10_000, 10_000, 0), 40_000);
        assert_eq!(When::Every(30_000).after(25_000, 40_000, 0), 40_000);
        assert_eq!(When::Every(30_000).after(5_000, 100_000, 0), 35_000);
    }

    #[test]
    fn some_days_skip_the_rest() {
        let thursday = 0;
        assert_eq!(When::Days(vec![1, 2, 3, 4, 5], 540).first(thursday, 0), 9 * HOUR);
        let friday_noon = DAY + 12 * HOUR;
        assert_eq!(When::Days(vec![1, 2, 3, 4, 5], 540).first(friday_noon, 0), 4 * DAY + 9 * HOUR);
        assert_eq!(When::Days(vec![6], 540).first(0, 0), 2 * DAY + 9 * HOUR);
    }

    #[test]
    fn phone_fields_round_trip() {
        assert_eq!(When::from_phone("weekdays", "9:00", &[], 0).unwrap().text(), "weekdays 09:00");
        assert_eq!(When::from_phone("days", "07:30", &[5, 1, 3, 3], 0).unwrap().text(), "mon,wed,fri 07:30");
        assert_eq!(When::from_phone("every", "", &[], 7200).unwrap().text(), "2h");
        assert!(When::from_phone("every", "", &[], 10).is_err() && When::from_phone("days", "09:00", &[], 0).is_err() && When::from_phone("daily", "9", &[], 0).is_err());
        assert_eq!(When::parse("mon,wed 10:00").unwrap().phone(), ("days", "10:00".to_string(), vec![1, 3], 0));
        assert_eq!(zone("+0130"), Some(5400));
        assert_eq!(zone("-0500"), Some(-18000));
    }

    #[test]
    fn plain_words_become_a_schedule() {
        let h = understand("every weekday at 9 check the open pull requests").unwrap();
        assert_eq!((h.when.text(), h.prompt.as_str()), ("weekdays 09:00".into(), "Check the open pull requests"));
        let h = understand("Look for bugs every 2 hours").unwrap();
        assert_eq!((h.when.text(), h.prompt.as_str()), ("2h".into(), "Look for bugs"));
        let h = understand("brief me on mail every morning").unwrap();
        assert_eq!(h.when.text(), "daily 08:00");
        let h = understand("on mon and fri at 8.30 pm send the report").unwrap();
        assert_eq!((h.when.text(), h.prompt.as_str()), ("mon,fri 20:30".into(), "Send the report"));
        let h = understand("tell me what changed in aurora 9:40").unwrap();
        assert_eq!((h.when.text(), h.prompt.as_str()), ("daily 09:40".into(), "Tell me what changed in aurora"));
        assert_eq!(understand("every hour look at the logs").unwrap().when.text(), "1h");
        assert_eq!(understand("every 30 minutes ping the site").unwrap().when.text(), "30m");
        assert!(understand("every day at 9").is_err());
    }
}
