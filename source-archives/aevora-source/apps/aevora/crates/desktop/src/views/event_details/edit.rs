//! What the date and time controls do to an event. An end before the start is
//! never refused: the other end moves along.

use core_model::calendar::{Event, When, recur};
use core_model::time::add_days;
use jiff::civil::{Date, DateTime, Time};
use jiff::{SignedDuration, ToSpan};

/// A time that comes this soon after midnight is taken as the next morning.
const NIGHT: SignedDuration = SignedDuration::from_hours(12);

fn length(start: DateTime, end: DateTime) -> SignedDuration {
    start.duration_until(end).max(SignedDuration::ZERO)
}

fn with_start(when: &When, start: DateTime) -> When {
    match when {
        When::Day { .. } => when.clone(),
        When::Time { start: old, end, zone } => {
            When::Time { start, end: start.saturating_add(length(*old, *end)), zone: zone.clone() }
        }
    }
}

/// Moves the event to `date`. Its length and clock times stay.
pub fn start_on(when: &When, date: Date) -> When {
    let days = when.first_date().duration_until(date).as_hours() / 24;
    when.moved(days).unwrap_or_else(|| when.clone())
}

pub fn start_at(when: &When, time: Time) -> When {
    with_start(when, when.first_date().to_datetime(time))
}

pub fn end_on(when: &When, date: Date) -> When {
    match when {
        When::Day { first, last } if date < *first => {
            let days = first.duration_until(*last).as_hours() / 24;
            When::Day { first: add_days(date, -days), last: date }
        }
        When::Day { first, .. } => When::Day { first: *first, last: date },
        When::Time { end, .. } => ending(when, date.to_datetime(end.time())),
    }
}

/// The end is the next time the clock shows `time` after the start, except in
/// an event of a day or more, which keeps its last day. Where that would make a
/// very long event, the start moves instead.
pub fn end_at(when: &When, time: Time) -> When {
    let When::Time { start, end, .. } = when else { return when.clone() };
    if length(*start, *end) >= SignedDuration::from_hours(24) {
        return ending(when, end.date().to_datetime(time));
    }
    let next_day = add_days(start.date(), 1).to_datetime(time);
    let same_day = start.date().to_datetime(time);
    ending(when, if same_day < *start && length(*start, next_day) <= NIGHT { next_day } else { same_day })
}

fn ending(when: &When, end: DateTime) -> When {
    let When::Time { start, end: old, zone } = when else { return when.clone() };
    let start = if end < *start { end.saturating_sub(length(*start, *old)) } else { *start };
    When::Time { start, end, zone: zone.clone() }
}

/// The days an event covers, as whole days.
pub fn whole_days(when: &When) -> When {
    match when {
        When::Day { .. } => when.clone(),
        When::Time { start, end, .. } => {
            let last = if end > start { end.saturating_sub(1.nanosecond()).date() } else { start.date() };
            When::Day { first: start.date(), last: last.max(start.date()) }
        }
    }
}

/// Clock times on the first of the days. `before` is what the event had before
/// it became one of whole days.
pub fn timed(when: &When, before: Option<&When>, hour: i8, zone: &str) -> When {
    let When::Day { first, .. } = when else { return when.clone() };
    if let Some(before) = before {
        return start_on(before, *first);
    }
    let start = first.at(hour.clamp(0, 23), 0, 0, 0);
    When::Time { start, end: start.saturating_add(1.hour()), zone: zone.into() }
}

/// The appearance at `date`, or the nearest one after it, or the last one
/// before it.
pub fn nearest(event: &Event, date: Date) -> Date {
    if recur::appearance(event, date).is_some() {
        return date;
    }
    let zone = event.when.zone();
    let around = |from: i64, to: i64| recur::occurrences(event, add_days(date, from), add_days(date, to), &zone);
    let after = || around(0, 60).into_iter().next().or_else(|| around(0, 1500).into_iter().next());
    let before = || around(-1500, 0).into_iter().next_back();
    after().or_else(before).map_or(event.when.first_date(), |o| o.key)
}

/// `stored`, with every field a person changed between `before` and `after`.
/// So a change made elsewhere at the same time is kept too.
pub fn merge(stored: Event, before: &Event, after: &Event) -> Event {
    let mut out = stored;
    macro_rules! take {
        ($($field:ident),*) => {
            $(if after.$field != before.$field {
                out.$field = after.$field.clone();
            })*
        };
    }
    take!(title, description, location, when, repeats, reminders, color, project, links);
    out
}

/// Whether the two look the same to a person.
pub fn same(a: &Event, b: &Event) -> bool {
    merge(a.clone(), a, b) == *a
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::calendar::{Frequency, Recurrence};
    use core_model::projects::Tint;
    use jiff::civil::{Weekday, date, time};

    fn timed_at(start: &str, end: &str) -> When {
        When::Time { start: start.parse().unwrap(), end: end.parse().unwrap(), zone: "UTC".into() }
    }

    #[test]
    fn moving_the_start_keeps_the_length() {
        let when = timed_at("2026-12-24T09:30", "2026-12-24T11:00");
        assert_eq!(start_at(&when, time(23, 0, 0, 0)), timed_at("2026-12-24T23:00", "2026-12-25T00:30"));
        assert_eq!(start_on(&when, date(2027, 1, 2)), timed_at("2027-01-02T09:30", "2027-01-02T11:00"));
        let days = When::Day { first: date(2026, 12, 24), last: date(2026, 12, 26) };
        let later = When::Day { first: date(2026, 12, 30), last: date(2027, 1, 1) };
        assert_eq!(start_on(&days, date(2026, 12, 30)), later);
    }

    #[test]
    fn an_end_before_the_start_moves_something() {
        let when = timed_at("2026-12-24T22:00", "2026-12-24T23:00");
        assert_eq!(end_at(&when, time(1, 0, 0, 0)), timed_at("2026-12-24T22:00", "2026-12-25T01:00"));
        let morning = timed_at("2026-12-24T10:00", "2026-12-24T11:00");
        assert_eq!(end_at(&morning, time(9, 0, 0, 0)), timed_at("2026-12-24T08:00", "2026-12-24T09:00"));
        let earlier = timed_at("2026-12-20T10:00", "2026-12-20T11:00");
        assert_eq!(end_on(&morning, date(2026, 12, 20)), earlier);
        let days = When::Day { first: date(2026, 12, 24), last: date(2026, 12, 26) };
        let moved = When::Day { first: date(2026, 12, 18), last: date(2026, 12, 20) };
        assert_eq!(end_on(&days, date(2026, 12, 20)), moved);
        let night = timed_at("2026-12-24T22:00", "2026-12-25T01:00");
        assert_eq!(end_at(&night, time(23, 30, 0, 0)), timed_at("2026-12-24T22:00", "2026-12-24T23:30"));
        let long = timed_at("2026-12-24T22:00", "2026-12-26T01:00");
        assert_eq!(end_at(&long, time(9, 0, 0, 0)), timed_at("2026-12-24T22:00", "2026-12-26T09:00"));
    }

    #[test]
    fn whole_days_remember_the_hours() {
        let when = timed_at("2026-12-24T22:00", "2026-12-25T00:00");
        let day = whole_days(&when);
        assert_eq!(day, When::Day { first: date(2026, 12, 24), last: date(2026, 12, 24) });
        let moved = start_on(&day, date(2026, 12, 28));
        assert_eq!(timed(&moved, Some(&when), 9, "UTC"), timed_at("2026-12-28T22:00", "2026-12-29T00:00"));
        assert_eq!(timed(&moved, None, 9, "UTC"), timed_at("2026-12-28T09:00", "2026-12-28T10:00"));
    }

    #[test]
    fn finds_the_appearance_to_show() {
        let mut event = Event::new("Standup", timed_at("2026-12-01T09:00", "2026-12-01T09:15"));
        event.repeats = Some(Recurrence { weekdays: vec![Weekday::Tuesday], ..Recurrence::new(Frequency::Weekly) });
        assert_eq!(nearest(&event, date(2026, 12, 22)), date(2026, 12, 22));
        assert_eq!(nearest(&event, date(2026, 12, 23)), date(2026, 12, 29));
        assert_eq!(nearest(&event, date(2026, 1, 1)), date(2026, 12, 1));
        let until = core_model::calendar::Ends::On { date: date(2026, 12, 10) };
        event.repeats.as_mut().unwrap().ends = until;
        assert_eq!(nearest(&event, date(2026, 12, 23)), date(2026, 12, 8));
        event.repeats = None;
        assert_eq!(nearest(&event, date(2030, 1, 1)), date(2026, 12, 1));
    }

    #[test]
    fn two_changes_at_once_are_both_kept() {
        let before = Event::new("Call", timed_at("2026-12-24T09:00", "2026-12-24T10:00"));
        let mine = Event { title: "Call Mira".into(), ..before.clone() };
        let theirs = Event { color: Tint::Green, rev: 7, ..before.clone() };
        let both = merge(theirs, &before, &mine);
        assert_eq!((both.title.as_str(), both.color, both.rev), ("Call Mira", Tint::Green, 7));
        assert!(!same(&before, &mine) && same(&before, &Event { rev: 3, ..before.clone() }));
    }
}
