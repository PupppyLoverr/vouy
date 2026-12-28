//! What a typed line such as "Pay rent fri 14:00 30m !high #home" asks for.

use super::{MAX_MINUTES, Priority, Task, is_tag};
use crate::Id;
use crate::time::add_days;
use jiff::civil::{Date, DateTime, Time, Weekday};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    Day,
    Hour,
    Length,
    Evening,
    Someday,
    Due,
    Priority,
    Tag,
    Project,
}

/// Words of the line that were read as something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: PartKind,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuickTask {
    pub title: String,
    /// The planned day.
    pub start: Option<Date>,
    pub at: Option<Time>,
    pub minutes: Option<u32>,
    pub evening: bool,
    pub someday: bool,
    /// The last day.
    pub due: Option<Date>,
    pub priority: Priority,
    pub tags: Vec<String>,
    pub project: Option<String>,
    /// In the order of the line.
    pub parts: Vec<Part>,
}

impl QuickTask {
    pub fn into_task(self, project: Option<Id>) -> Task {
        let mut task = Task::new(self.title);
        match self.start {
            Some(day) if self.evening && self.at.is_none() => task.plan_evening(day),
            day => task.plan(day, self.at),
        }
        if self.someday {
            task.set_someday(true);
        }
        task.set_minutes(self.minutes);
        task.due = self.due;
        task.priority = self.priority;
        task.tags = self.tags;
        task.project = project;
        task
    }
}

/// No reading takes more words than this.
const MOST_WORDS: usize = 8;

enum Found {
    Tag(String),
    Project(String),
    Priority(Priority),
    Day(Date),
    Hour(Time, Option<u32>),
    Length(u32),
    Evening,
    Someday,
    Due(Date),
    /// Looks like something, but stays in the title.
    Words,
}

/// Reads a line. `now` is the time on the wall.
pub fn parse_quick(text: &str, now: DateTime) -> QuickTask {
    parse_quick_except(text, now, &[])
}

/// Like [`parse_quick`], with words that the person wants to keep as words.
/// Each is the text of a [`Part`] as it was typed.
pub fn parse_quick_except(text: &str, now: DateTime, except: &[String]) -> QuickTask {
    let words: Vec<&str> = text.split_whitespace().collect();
    let place = |word: &str| word.as_ptr() as usize - text.as_ptr() as usize;
    let quoted = quoted(text);
    let is_quoted = |word: &str| {
        let next = quoted.partition_point(|q| q.end <= place(word));
        quoted.get(next).is_some_and(|q| q.contains(&place(word)))
    };
    let mut out = QuickTask::default();
    let mut kept: Vec<&str> = Vec::new();
    let (mut i, mut after_due) = (0, false);
    while i < words.len() {
        let free = words[i..].iter().take(MOST_WORDS).take_while(|w| !is_quoted(w)).count();
        let Some((found, used)) = find(&words[i..i + free], &out, now.date(), after_due) else {
            kept.push(words[i]);
            (i, after_due) = (i + 1, false);
            continue;
        };
        let last = words[i + used - 1];
        let range = place(words[i])..place(last) + last.len();
        let is_kept = except.iter().any(|e| e.eq_ignore_ascii_case(&text[range.clone()]));
        let found = if is_kept { Found::Words } else { found };
        after_due = matches!(found, Found::Due(_));
        let kind = match found {
            Found::Tag(tag) => {
                out.tags.push(tag);
                PartKind::Tag
            }
            Found::Project(name) => {
                out.project = Some(name);
                PartKind::Project
            }
            Found::Priority(priority) => {
                out.priority = priority;
                PartKind::Priority
            }
            Found::Day(day) => {
                out.start = Some(day);
                PartKind::Day
            }
            Found::Hour(at, minutes) => {
                (out.at, out.minutes) = (Some(at), out.minutes.or(minutes));
                PartKind::Hour
            }
            Found::Length(minutes) => {
                out.minutes = Some(minutes);
                PartKind::Length
            }
            Found::Evening => {
                (out.start, out.evening) = (Some(now.date()), true);
                PartKind::Evening
            }
            Found::Someday => {
                out.someday = true;
                PartKind::Someday
            }
            Found::Due(day) => {
                out.due = Some(day);
                PartKind::Due
            }
            Found::Words => {
                kept.extend(&words[i..i + used]);
                i += used;
                continue;
            }
        };
        out.parts.push(Part { kind, range });
        i += used;
    }
    // "Tonight at 8" is not in the morning.
    if let Some(at) = out.at.filter(|at| out.evening && (5..12).contains(&at.hour())) {
        out.at = Some(at + jiff::Span::new().hours(12));
    }
    if let (Some(at), None) = (out.at, out.start) {
        out.start = Some(if at < now.time() { add_days(now.date(), 1) } else { now.date() });
    }
    out.title = kept.join(" ");
    if out.title.is_empty() {
        out.title = text.trim().to_string();
    }
    out
}

/// The parts of a line between two double quotes. The first one stands at the
/// start of a word, so that 5" is a size.
fn quoted(text: &str) -> Vec<Range<usize>> {
    let is_quote = |c: char| matches!(c, '"' | '\u{201c}' | '\u{201d}' | '\u{201e}');
    let (mut out, mut start, mut before) = (Vec::new(), None, ' ');
    for (at, c) in text.char_indices() {
        if is_quote(c) {
            match start.take() {
                Some(from) => out.push(from..at + c.len_utf8()),
                None => start = before.is_whitespace().then_some(at),
            }
        }
        before = c;
    }
    out
}

fn find(words: &[&str], so_far: &QuickTask, today: Date, after_due: bool) -> Option<(Found, usize)> {
    let first = *words.first()?;
    if let Some(tag) = first.strip_prefix('#').filter(|t| is_tag(t)) {
        return Some((Found::Tag(tag.into()), 1));
    }
    if let Some(name) = first.strip_prefix('@').filter(|p| is_tag(p)) {
        return Some((Found::Project(name.into()), 1));
    }
    if let Some(priority) = first.strip_prefix('!').and_then(parse_priority) {
        return Some((Found::Priority(priority), 1));
    }
    let lead = lower(first);
    let has_day = so_far.start.is_some() || so_far.someday;
    match lead.as_str() {
        "by" | "due" | "until" => {
            let rest = &words[1..];
            if let Some((day, used)) = parse_date(rest, today) {
                return Some((if so_far.due.is_none() { Found::Due(day) } else { Found::Words }, used + 1));
            }
            // A last hour is not the hour it is planned for.
            return read_hour(rest).map(|(.., used)| (Found::Words, used + 1));
        }
        // "In 30 min" is not a length.
        "in" => {
            if let Some((_, used)) = read_length(&words[1..]) {
                return Some((Found::Words, used + 1));
            }
        }
        "tonight" if !has_day => return Some((Found::Evening, 1)),
        "this" if !has_day && words.get(1).is_some_and(|w| lower(w) == "evening") => {
            return Some((Found::Evening, 2));
        }
        "someday" if !has_day && so_far.at.is_none() => return Some((Found::Someday, 1)),
        _ => {}
    }
    if !has_day && let Some((day, used)) = parse_date(words, today) {
        return Some((Found::Day(day), used));
    }
    if so_far.at.is_none()
        && !so_far.someday
        && let Some((at, minutes, used)) = read_hour(words)
    {
        return Some((if after_due { Found::Words } else { Found::Hour(at, minutes) }, used));
    }
    let length = read_length(words).filter(|_| so_far.minutes.is_none());
    length.map(|(minutes, used)| (Found::Length(minutes), used))
}

fn lower(word: &str) -> String {
    word.trim_end_matches([',', '.', ';']).to_lowercase()
}

/// An hour, or two with a line or "to" between them, which give a length too.
fn read_hour(words: &[&str]) -> Option<(Time, Option<u32>, usize)> {
    let lead = usize::from(lower(words.first()?) == "from");
    let (from, length, used) = read_one_hour(&words[lead..])?;
    let used = lead + used;
    if length.is_none()
        && words.get(used).is_some_and(|w| matches!(lower(w).as_str(), "-" | "\u{2013}" | "to" | "until"))
        && let Some((to, None, more)) = read_one_hour(&words[used + 1..])
        && let Some(length) = minutes_between(from, to)
    {
        return Some((from, Some(length), used + 1 + more));
    }
    Some((from, length, used))
}

fn minutes_between(from: Time, to: Time) -> Option<u32> {
    let minute = |t: Time| i32::from(t.hour()) * 60 + i32::from(t.minute());
    let length = (minute(to) - minute(from)).rem_euclid(MAX_MINUTES as i32) as u32;
    (length > 0).then_some(length)
}

fn read_one_hour(words: &[&str]) -> Option<(Time, Option<u32>, usize)> {
    let lead = usize::from(lower(words.first()?) == "at");
    let word = lower(words.get(lead)?);
    let bare = lead == 1;
    if let Some((from, to)) = word.split_once(['-', '\u{2013}']) {
        let from_time = hour(from, bare)?;
        let to_time = hour(to, bare || from.contains([':', '.']))?;
        return minutes_between(from_time, to_time).map(|length| (from_time, Some(length), lead + 1));
    }
    if let Some(half) = words.get(lead + 1).map(|w| lower(w)).filter(|w| w == "am" || w == "pm")
        && let Some(time) = hour(&format!("{word}{half}"), true)
    {
        return Some((time, None, lead + 2));
    }
    hour(&word, bare).map(|time| (time, None, lead + 1))
}

/// "14:00", "9.30", "2pm" or "2:30pm", and "14" when it is `bare`.
fn hour(text: &str, bare: bool) -> Option<Time> {
    let half = ["am", "pm"].into_iter().find(|half| text.ends_with(half));
    let digits = half.map_or(text, |half| text.trim_end_matches(half));
    let number = |t: &str, least: usize| {
        let ok = (least..=2).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
        t.parse::<i8>().ok().filter(|_| ok)
    };
    let (hour, minute) = match digits.split_once([':', '.']) {
        Some((hour, minute)) => (number(hour, 1)?, number(minute, 2)?),
        None if bare || half.is_some() => (number(digits, 1)?, 0),
        None => return None,
    };
    let hour = match half {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some("pm") => hour % 12 + 12,
        Some(_) => hour % 12,
        None => hour,
    };
    Time::new(hour, minute, 0, 0).ok()
}

/// "30m", "30 min", "1h", "1h30", "1h 30m", "1.5h" or "2 hours", also after
/// "for".
fn read_length(words: &[&str]) -> Option<(u32, usize)> {
    let lead = usize::from(lower(words.first()?) == "for");
    let words = &words[lead..];
    let (mut minutes, mut used, is_whole) = one_length(words)?;
    if is_whole
        && let Some((more, more_used, false)) = one_length(&words[used..])
        && more < 60
    {
        (minutes, used) = (minutes + more, used + more_used);
    }
    (1..=MAX_MINUTES).contains(&minutes).then_some((minutes, used + lead))
}

/// The last value tells whether these are hours that minutes can follow.
fn one_length(words: &[&str]) -> Option<(u32, usize, bool)> {
    let word = lower(words.first()?);
    let digits = word.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(word.len());
    let (number, unit) = word.split_at(digits);
    let (unit, used) = if unit.is_empty() { (lower(words.get(1)?), 2) } else { (unit.to_string(), 1) };
    if number.is_empty() || number.len() > 5 {
        return None;
    }
    if matches!(unit.as_str(), "min" | "mins" | "minute" | "minutes") || (unit == "m" && used == 1) {
        return Some((number.parse().ok()?, used, false));
    }
    if matches!(unit.as_str(), "h" | "hr" | "hrs" | "hour" | "hours") {
        let minutes = number.parse::<f64>().ok()? * 60.0;
        return (minutes.fract() == 0.0).then_some((minutes as u32, used, !number.contains('.')));
    }
    let more = unit.strip_prefix('h').filter(|_| used == 1)?;
    let more = more.trim_end_matches("min").trim_end_matches('m');
    let more = more.parse::<u32>().ok().filter(|m| more.len() == 2 && *m < 60)?;
    Some((number.parse::<u32>().ok()? * 60 + more, 1, false))
}

fn parse_priority(text: &str) -> Option<Priority> {
    match text.to_lowercase().as_str() {
        "high" | "h" | "1" => Some(Priority::High),
        "medium" | "med" | "m" | "2" => Some(Priority::Medium),
        "low" | "l" | "3" => Some(Priority::Low),
        _ => None,
    }
}

/// Reads a date from the start of `words` and says how many words it took.
pub fn parse_date(words: &[&str], today: Date) -> Option<(Date, usize)> {
    let lower: Vec<String> = words.iter().take(4).map(|w| w.trim_end_matches([',', '.']).to_lowercase()).collect();
    let word = |i: usize| lower.get(i).map(String::as_str).unwrap_or("");
    if matches!(word(0), "on" | "by" | "due") && words.len() > 1 {
        return parse_date(&words[1..], today).map(|(d, n)| (d, n + 1));
    }
    match word(0) {
        "today" | "tonight" => return Some((today, 1)),
        "tomorrow" | "tmr" => return Some((add_days(today, 1), 1)),
        "next" => {
            if word(1) == "week" {
                return Some((next_weekday(today, Weekday::Monday), 2));
            }
            if word(1) == "month" {
                let first = today.first_of_month().saturating_add(jiff::Span::new().months(1));
                return Some((first, 2));
            }
            return weekday(word(1)).map(|w| (next_weekday(today, w), 2));
        }
        "in" => {
            let count: i64 = word(1).parse().ok().filter(|n| (0..=3650).contains(n))?;
            let days = match word(2) {
                "day" | "days" => count,
                "week" | "weeks" => count * 7,
                _ => return None,
            };
            return Some((add_days(today, days), 3));
        }
        _ => {}
    }
    if let Ok(exact) = word(0).parse::<Date>()
        && word(0).len() == 10
    {
        return Some((exact, 1));
    }
    if let Some(day) = weekday(word(0)) {
        return Some((next_weekday(today, day), 1));
    }
    let (day, month) = match (day_number(word(0)), month(word(1))) {
        (Some(day), Some(month)) => (day, month),
        _ => (day_number(word(1))?, month(word(0))?),
    };
    if let Some(year) = word(2).parse().ok().filter(|year| (today.year()..today.year() + 50).contains(year)) {
        return Some((Date::new(year, month, day).ok()?, 3));
    }
    let this_year = Date::new(today.year(), month, day).ok();
    let due = match this_year {
        Some(d) if d >= today => d,
        _ => Date::new(today.year() + 1, month, day).ok()?,
    };
    Some((due, 2))
}

fn day_number(text: &str) -> Option<i8> {
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let suffix = &text[digits.len()..];
    let ok = matches!(suffix, "" | "st" | "nd" | "rd" | "th");
    digits.parse().ok().filter(|d| ok && (1..=31).contains(d))
}

fn next_weekday(today: Date, day: Weekday) -> Date {
    let ahead = i64::from(today.weekday().until(day));
    add_days(today, if ahead == 0 { 7 } else { ahead })
}

fn weekday(text: &str) -> Option<Weekday> {
    Some(match text {
        "mon" | "monday" => Weekday::Monday,
        "tue" | "tues" | "tuesday" => Weekday::Tuesday,
        "wed" | "wednesday" => Weekday::Wednesday,
        "thu" | "thur" | "thurs" | "thursday" => Weekday::Thursday,
        "fri" | "friday" => Weekday::Friday,
        "sat" | "saturday" => Weekday::Saturday,
        "sun" | "sunday" => Weekday::Sunday,
        _ => return None,
    })
}

fn month(text: &str) -> Option<i8> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let at = MONTHS.iter().position(|m| {
        *m == text || (text.len() == 3 && m.starts_with(text)) || (text == "sept" && *m == "september")
    })?;
    Some(at as i8 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    /// A Thursday.
    const NOW: DateTime = date(2026, 12, 24).at(10, 0, 0, 0);

    fn quick(text: &str) -> QuickTask {
        parse_quick(text, NOW)
    }

    #[test]
    fn reads_a_quick_line() {
        let q = quick("Pay rent tomorrow !high #home @Flat");
        assert_eq!(q.title, "Pay rent");
        assert_eq!((q.start, q.due), (Some(date(2026, 12, 25)), None));
        assert_eq!(q.priority, Priority::High);
        assert_eq!(q.tags, ["home"]);
        assert_eq!(q.project.as_deref(), Some("Flat"));
    }

    #[test]
    fn reads_many_kinds_of_date() {
        for (text, start) in [
            ("a today", date(2026, 12, 24)),
            ("a fri", date(2026, 12, 25)),
            ("a on Friday", date(2026, 12, 25)),
            ("a thursday", date(2026, 12, 31)),
            ("a next week", date(2026, 12, 28)),
            ("a next month", date(2027, 1, 1)),
            ("a in 3 days", date(2026, 12, 27)),
            ("a in 2 weeks", date(2027, 1, 7)),
            ("a 3 jan", date(2027, 1, 3)),
            ("a 2027-02-28", date(2027, 2, 28)),
            ("a 5 may 2028", date(2028, 5, 5)),
            ("a may 5, 2028", date(2028, 5, 5)),
        ] {
            let q = quick(text);
            assert_eq!((q.title.as_str(), q.start, q.due), ("a", Some(start), None), "{text}");
        }
        for text in ["a by March 2nd", "a due 2 march", "a until mar 2"] {
            let q = quick(text);
            assert_eq!((q.title.as_str(), q.start, q.due), ("a", None, Some(date(2027, 3, 2))), "{text}");
        }
    }

    #[test]
    fn ordinary_words_stay_in_the_title() {
        for text in
            ["Call the 3 suppliers", "March through the park", "Fix issue #42", "Meet in 5 places", "Wow!", "31 feb"]
        {
            let q = quick(text);
            assert_eq!((q.title.as_str(), q.start, q.due), (text, None, None));
            assert!(q.parts.is_empty(), "{text}");
        }
        assert_eq!(quick("tomorrow").title, "tomorrow");
    }

    /// What was read, as short words: the day of December, the hour, the length.
    fn short(q: &QuickTask) -> String {
        let mut out = vec![q.title.clone()];
        let day = |d: Date| time_diff(d).to_string();
        out.extend(q.start.map(|d| format!("+{}", day(d))));
        out.extend(q.at.map(crate::clock::hour_text));
        out.extend(q.minutes.map(|m| format!("{m}m")));
        out.extend(q.evening.then(|| "evening".to_string()));
        out.extend(q.someday.then(|| "someday".to_string()));
        out.extend(q.due.map(|d| format!("due +{}", day(d))));
        out.join(", ")
    }

    fn time_diff(day: Date) -> i32 {
        NOW.date().until(day).unwrap().get_days()
    }

    #[test]
    fn forty_phrases_are_read_as_people_mean_them() {
        for (text, wanted) in [
            ("a fri 14:00", "a, +1, 14:00"),
            ("a 14:00", "a, +0, 14:00"),
            ("a 9.30", "a, +1, 09:30"),
            ("a 09:59", "a, +1, 09:59"),
            ("a 10:00", "a, +0, 10:00"),
            ("a 2pm", "a, +0, 14:00"),
            ("a 2 PM", "a, +0, 14:00"),
            ("a at 2:30pm", "a, +0, 14:30"),
            ("a 12am", "a, +1, 00:00"),
            ("a 12pm", "a, +0, 12:00"),
            ("a 13pm", "a 13pm"),
            ("a at 14", "a, +0, 14:00"),
            ("a at 14, bring tea", "a bring tea, +0, 14:00"),
            ("a 14", "a 14"),
            ("a at 25", "a at 25"),
            ("a 24:00", "a 24:00"),
            ("a 14:60", "a 14:60"),
            ("a version 1.5", "a version 1.5"),
            ("a 30m", "a, 30m"),
            ("a 30 min", "a, 30m"),
            ("a 30 m", "a 30 m"),
            ("a 1h", "a, 60m"),
            ("a for 2 hours", "a, 120m"),
            ("a 1h30", "a, 90m"),
            ("a 1h 30m", "a, 90m"),
            ("a 1.5h", "a, 90m"),
            ("a 0 min", "a 0 min"),
            ("a 25h", "a 25h"),
            ("a in 30 min", "a in 30 min"),
            ("a 14:00-15:30", "a, +0, 14:00, 90m"),
            ("a fri 23:00-01:00", "a, +1, 23:00, 120m"),
            ("a at 14-16", "a, +0, 14:00, 120m"),
            ("a 14:00 - 15:30", "a, +0, 14:00, 90m"),
            ("a from 2pm to 3pm", "a, +0, 14:00, 60m"),
            ("a 14:00 to Bo", "a to Bo, +0, 14:00"),
            ("a from 14 fri", "a from 14, +1"),
            ("a 14-16", "a 14-16"),
            ("a tomorrow 9.30 45m by 28 dec", "a, +1, 09:30, 45m, due +4"),
            ("a by fri", "a, due +1"),
            ("a due fri", "a, due +1"),
            ("a until fri at 14:00", "a at 14:00, due +1"),
            ("a by 5pm", "a by 5pm"),
            ("a fri by mon", "a, +1, due +4"),
            ("a by fri by mon", "a by mon, due +1"),
            ("a tonight", "a, +0, evening"),
            ("a this evening 20m", "a, +0, 20m, evening"),
            ("a tonight at 20:00", "a, +0, 20:00, evening"),
            ("a tonight at 8", "a, +0, 20:00, evening"),
            ("a at 8 tonight", "a, +0, 20:00, evening"),
            ("a someday", "a, someday"),
            ("a someday fri 14:00", "a fri 14:00, someday"),
            ("a fri someday", "a someday, +1"),
            ("Read \"Tomorrow at 14:00\" fri", "Read \"Tomorrow at 14:00\", +1"),
            ("Buy 5\" pipe fri", "Buy 5\" pipe, +1"),
            ("Fridays 30ml 14:00h", "Fridays 30ml 14:00h"),
        ] {
            assert_eq!(short(&quick(text)), wanted, "{text}");
        }
    }

    #[test]
    fn a_long_text_is_read_at_once() {
        let start = std::time::Instant::now();
        for word in ["word ", "\"a\" "] {
            assert_eq!(quick(&word.repeat(50_000)).parts, []);
        }
        assert!(start.elapsed().as_secs_f32() < 2.0);
    }

    #[test]
    fn the_words_that_were_read_are_known_and_can_be_put_back() {
        let text = "Pay  rent next friday, at 14 for 1h !high #home @garden by 3 jan";
        let q = quick(text);
        let read: Vec<_> = q.parts.iter().map(|p| (p.kind, &text[p.range.clone()])).collect();
        assert_eq!(
            read,
            [
                (PartKind::Day, "next friday,"),
                (PartKind::Hour, "at 14"),
                (PartKind::Length, "for 1h"),
                (PartKind::Priority, "!high"),
                (PartKind::Tag, "#home"),
                (PartKind::Project, "@garden"),
                (PartKind::Due, "by 3 jan"),
            ]
        );
        let q = parse_quick_except(text, NOW, &["At 14".into(), "#home".into()]);
        assert_eq!((q.title.as_str(), q.at, q.tags.len()), ("Pay rent at 14 #home", None, 0));
        assert_eq!((q.start, q.minutes), (Some(date(2026, 12, 25)), Some(60)));
    }

    #[test]
    fn a_line_becomes_a_task() {
        let task = quick("Water the ferns tonight 10m").into_task(None);
        assert!(task.is_evening(NOW.date()) && task.minutes() == Some(10) && task.due.is_none());
        let task = quick("Learn to sail someday").into_task(None);
        assert!(task.is_someday() && task.start.is_none());
        let task = quick("Call Ana fri 14:00 by mon").into_task(None);
        assert_eq!((task.start, task.due), (Some(date(2026, 12, 25)), Some(date(2026, 12, 28))));
        assert_eq!(task.at(), Some(Time::constant(14, 0, 0, 0)));
    }
}
