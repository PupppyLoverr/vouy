use super::recur::Recurrence;
use crate::projects::Tint;
use crate::store::Record;
use crate::{Id, Ref};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp, ZonedDateTime};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// When something happens. A timed event keeps the wall clock time and the
/// zone it was made in, so it never moves when the computer changes zone or a
/// clock change passes.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "kind")]
pub enum When {
    /// Whole days. `last` is included.
    Day {
        first: Date,
        last: Date,
    },
    Time {
        start: DateTime,
        end: DateTime,
        zone: String,
    },
}

impl When {
    pub fn zone(&self) -> TimeZone {
        match self {
            When::Day { .. } => crate::time::local_zone(),
            When::Time { zone, .. } => TimeZone::get(zone).unwrap_or_else(|_| crate::time::local_zone()),
        }
    }

    pub fn is_all_day(&self) -> bool {
        matches!(self, When::Day { .. })
    }

    /// The first day in the event's own zone.
    pub fn first_date(&self) -> Date {
        match self {
            When::Day { first, .. } => *first,
            When::Time { start, .. } => start.date(),
        }
    }

    pub fn last_date(&self) -> Date {
        match self {
            When::Day { last, .. } => *last,
            When::Time { end, .. } => end.date(),
        }
    }

    /// The same clock times some days later, or `None` past the end of the
    /// calendar.
    pub fn moved(&self, days: i64) -> Option<When> {
        let step = Span::new().try_days(days).ok()?;
        let day = |date: Date| date.checked_add(step).ok();
        let time = |at: DateTime| at.checked_add(step).ok();
        Some(match self {
            When::Day { first, last } => When::Day { first: day(*first)?, last: day(*last)? },
            When::Time { start, end, zone } => {
                When::Time { start: time(*start)?, end: time(*end)?, zone: zone.clone() }
            }
        })
    }

    /// Start and end as moments in `view`. An all-day event covers whole days
    /// there, so it stays on its date in every zone. When a clock change skips
    /// the start and pushes it past the end, the event keeps its length.
    pub fn span(&self, view: &TimeZone) -> Option<(ZonedDateTime, ZonedDateTime)> {
        match self {
            When::Day { first, last } => {
                let start = first.to_zoned_datetime(view.clone()).ok()?;
                let end = crate::time::add_days(*last.max(first), 1).to_zoned_datetime(view.clone()).ok()?;
                Some((start, end))
            }
            When::Time { start, end, .. } => {
                let zone = self.zone();
                let length = start.duration_until(*end).max(SignedDuration::ZERO);
                let start = zone.to_ambiguous_zoned_datetime(*start).compatible().ok()?;
                let end = zone.to_ambiguous_zoned_datetime(*end).compatible().ok()?;
                let end = if end < start { start.checked_add(length).ok()? } else { end };
                Some((start.with_time_zone(view.clone()), end.with_time_zone(view.clone())))
            }
        }
    }
}

/// Minutes before the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Reminder(pub u32);

/// What is different on one date of a repeating event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "change")]
pub enum Change {
    Skip,
    Edit {
        when: When,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: Id,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub location: String,
    pub when: When,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeats: Option<Recurrence>,
    /// Changes to single dates, by the date the series would have used.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub changes: BTreeMap<Date, Change>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<Reminder>,
    #[serde(default)]
    pub color: Tint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Ref>,
    pub created: Timestamp,
    pub updated: Timestamp,
    #[serde(default)]
    pub rev: u64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Event {
    pub fn new(title: impl Into<String>, when: When) -> Self {
        let now = crate::time::now();
        Self {
            id: Id::new("e"),
            title: title.into(),
            description: String::new(),
            location: String::new(),
            when,
            repeats: None,
            changes: BTreeMap::new(),
            reminders: Vec::new(),
            color: Tint::Neutral,
            project: None,
            links: Vec::new(),
            created: now,
            updated: now,
            rev: 0,
            extra: Map::new(),
        }
    }
}

impl Record for Event {
    const FORMAT: &'static str = "aevora-calendar";
    const VERSION: u32 = 1;
    fn id(&self) -> &Id {
        &self.id
    }
}

/// One appearance of an event on the calendar.
#[derive(Clone, Debug, PartialEq)]
pub struct Occurrence {
    pub event: Id,
    /// The date the series gives this appearance, which names it in `changes`.
    pub key: Date,
    pub title: String,
    pub location: String,
    pub color: Tint,
    pub all_day: bool,
    /// In the zone the calendar is shown in.
    pub start: ZonedDateTime,
    pub end: ZonedDateTime,
    pub repeats: bool,
}

/// Which dates of a repeating event an edit is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    This,
    Following,
    All,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timed(start: &str, end: &str, zone: &str) -> When {
        When::Time { start: start.parse().unwrap(), end: end.parse().unwrap(), zone: zone.into() }
    }

    fn all_day(first: &str, last: &str) -> When {
        When::Day { first: first.parse().unwrap(), last: last.parse().unwrap() }
    }

    fn shown(when: &When, view: &str) -> (String, String) {
        let (start, end) = when.span(&TimeZone::get(view).unwrap()).unwrap();
        let text = |at: ZonedDateTime| at.strftime("%Y-%m-%d %H:%M %:z").to_string();
        (text(start), text(end))
    }

    fn pair(start: &str, end: &str) -> (String, String) {
        (start.into(), end.into())
    }

    #[test]
    fn an_all_day_event_covers_the_same_dates_in_every_zone() {
        let when = all_day("2026-03-08", "2026-03-08");
        assert_eq!(shown(&when, "America/New_York"), pair("2026-03-08 00:00 -05:00", "2026-03-09 00:00 -04:00"));
        assert_eq!(shown(&when, "Asia/Kolkata"), pair("2026-03-08 00:00 +05:30", "2026-03-09 00:00 +05:30"));
    }

    #[test]
    fn an_event_that_a_clock_change_skips_keeps_its_length() {
        let short = timed("2026-03-29T02:30", "2026-03-29T02:45", "Europe/Berlin");
        assert_eq!(shown(&short, "Europe/Berlin"), pair("2026-03-29 03:30 +02:00", "2026-03-29 03:45 +02:00"));
        let past = timed("2026-03-29T02:30", "2026-03-29T03:15", "Europe/Berlin");
        assert_eq!(shown(&past, "Europe/Berlin"), pair("2026-03-29 03:30 +02:00", "2026-03-29 04:15 +02:00"));
    }

    #[test]
    fn a_time_that_comes_twice_is_the_first_one() {
        let when = timed("2026-11-01T01:30", "2026-11-01T03:00", "America/New_York");
        assert_eq!(shown(&when, "America/New_York"), pair("2026-11-01 01:30 -04:00", "2026-11-01 03:00 -05:00"));
    }

    #[test]
    fn an_end_before_the_start_does_no_harm() {
        let when = timed("2026-06-01T10:00", "2026-06-01T09:00", "UTC");
        assert_eq!(shown(&when, "UTC"), pair("2026-06-01 10:00 +00:00", "2026-06-01 10:00 +00:00"));
        let days = shown(&all_day("2026-06-02", "2026-06-01"), "UTC");
        assert_eq!(days, pair("2026-06-02 00:00 +00:00", "2026-06-03 00:00 +00:00"));
    }

    #[test]
    fn moving_by_days_keeps_the_clock_times() {
        let when = timed("2026-03-28T23:00", "2026-03-29T01:00", "Europe/Berlin");
        assert_eq!(when.moved(-28), Some(timed("2026-02-28T23:00", "2026-03-01T01:00", "Europe/Berlin")));
        assert_eq!(all_day("2026-12-31", "2027-01-02").moved(1), Some(all_day("2027-01-01", "2027-01-03")));
        assert_eq!((when.moved(i64::MAX), when.moved(i64::MIN), when.moved(4_000_000)), (None, None, None));
    }
}
