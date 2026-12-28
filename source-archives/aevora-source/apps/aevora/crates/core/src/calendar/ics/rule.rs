//! The `RRULE` text of a repeating event.

use super::write::{day, moment};
use super::{read, zones};
use crate::calendar::event::{Event, When};
use crate::calendar::recur::{Ends, Frequency, LAST, Recurrence, is_last_of_its_weekday};
use crate::time::add_days;
use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use std::collections::BTreeMap;

pub fn write(rule: &Recurrence, event: &Event) -> String {
    let first = event.when.first_date();
    let interval = rule.interval.max(1);
    let (every, on) = match rule.every {
        Frequency::Daily => ("DAILY", String::new()),
        Frequency::Weekly => {
            let days: Vec<&str> = rule.days(first).into_iter().map(zones::weekday).collect();
            ("WEEKLY", format!(";BYDAY={};WKST=MO", days.join(",")))
        }
        Frequency::Monthly if rule.by_weekday => {
            ("MONTHLY", format!(";BYDAY={}{}", rule.nth(first), zones::weekday(first.weekday())))
        }
        Frequency::Monthly => ("MONTHLY", format!(";BYMONTHDAY={}", first.day())),
        Frequency::Yearly => ("YEARLY", format!(";BYMONTH={};BYMONTHDAY={}", first.month(), first.day())),
    };
    let ends = match (&rule.ends, &event.when) {
        (Ends::Never, _) => String::new(),
        (Ends::After { count }, _) => format!(";COUNT={count}"),
        (Ends::On { date }, When::Day { .. }) => format!(";UNTIL={}", day(*date)),
        (Ends::On { date }, When::Time { start, .. }) => {
            let last = event.when.zone().to_timestamp(date.to_datetime(start.time()));
            last.map_or_else(|_| String::new(), |at| format!(";UNTIL={}", moment(at)))
        }
    };
    let interval = if interval == 1 { String::new() } else { format!(";INTERVAL={interval}") };
    format!("FREQ={every}{interval}{on}{ends}")
}

/// Reads a rule for an event that starts at `start`, on the clocks of `zone` if
/// it has one. `None` when this app cannot repeat an event in exactly that way.
pub fn read(text: &str, start: DateTime, zone: Option<&str>) -> Option<Recurrence> {
    let mut parts = Parts::new(text)?;
    let first = start.date();
    let mut rule = Recurrence::new(match parts.take("FREQ")?.as_str() {
        "DAILY" => Frequency::Daily,
        "WEEKLY" => Frequency::Weekly,
        "MONTHLY" => Frequency::Monthly,
        "YEARLY" => Frequency::Yearly,
        _ => return None,
    });
    rule.interval = parts.take("INTERVAL").map_or(Some(1), |n| n.parse().ok()).filter(|n| *n > 0)?;
    rule.ends = match (parts.take("COUNT"), parts.take("UNTIL")) {
        (None, None) => Ends::Never,
        (Some(count), None) => Ends::After { count: count.parse().ok().filter(|n| *n > 0)? },
        (None, Some(until)) => Ends::On { date: last_date(&until, start, zone)? },
        (Some(_), Some(_)) => return None,
    };
    let week_start = parts.take("WKST").map_or(Some(Weekday::Monday), |day| weekday(&day))?;
    if !parts.time_fits(start.time()) {
        return None;
    }
    let days = parts.days()?;
    match rule.every {
        Frequency::Daily if !days.is_empty() => {
            rule.every = Frequency::Weekly;
            rule.weekdays = plain(&days).filter(|_| rule.interval == 1)?;
        }
        Frequency::Daily => {}
        Frequency::Weekly => {
            rule.weekdays = plain(&days)?;
            if rule.interval > 1 && !same_weeks(&rule.days(first), first.weekday(), week_start) {
                return None;
            }
        }
        Frequency::Monthly if !days.is_empty() => in_month(&mut rule, &days, first)?,
        Frequency::Monthly => parts.expect("BYMONTHDAY", first.day())?,
        Frequency::Yearly => {
            let (month, date, weekday) = (parts.has("BYMONTH"), parts.has("BYMONTHDAY"), !days.is_empty());
            if (!month && (date || weekday)) || (date && weekday) {
                return None;
            }
            parts.expect("BYMONTH", first.month())?;
            parts.expect("BYMONTHDAY", first.day())?;
            if !days.is_empty() {
                rule.every = Frequency::Monthly;
                rule.interval = rule.interval.checked_mul(12)?;
                in_month(&mut rule, &days, first)?;
            }
        }
    }
    parts.0.is_empty().then_some(rule)
}

/// The values of a rule by their name. What is left at the end was not
/// understood.
struct Parts(BTreeMap<String, String>);

impl Parts {
    fn new(text: &str) -> Option<Self> {
        let mut parts = BTreeMap::new();
        for part in text.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let (name, value) = part.split_once('=')?;
            if parts.insert(name.to_ascii_uppercase(), value.to_ascii_uppercase()).is_some() {
                return None;
            }
        }
        Some(Self(parts))
    }

    fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    fn take(&mut self, name: &str) -> Option<String> {
        self.0.remove(name)
    }

    /// `None` when the part is there with another value.
    fn expect(&mut self, name: &str, value: i8) -> Option<()> {
        self.take(name).is_none_or(|text| text.parse() == Ok(value)).then_some(())
    }

    /// Some programs repeat the time of the start in the rule.
    fn time_fits(&mut self, time: Time) -> bool {
        let parts = [("BYHOUR", time.hour()), ("BYMINUTE", time.minute()), ("BYSECOND", time.second())];
        parts.into_iter().all(|(name, value)| self.expect(name, value).is_some())
    }

    /// The weekdays, each with its number in the month if it has one.
    fn days(&mut self) -> Option<Vec<(Option<i8>, Weekday)>> {
        let position = self.take("BYSETPOS");
        let Some(text) = self.take("BYDAY") else { return position.is_none().then(Vec::new) };
        let read = |text: &str| {
            let (number, day) = text.split_at_checked(text.len().checked_sub(2)?)?;
            Some((if number.is_empty() { None } else { Some(number.parse().ok()?) }, weekday(day)?))
        };
        let mut days = text.split(',').map(|day| read(day.trim())).collect::<Option<Vec<_>>>()?;
        if let Some(position) = position {
            let [(number @ None, _)] = days.as_mut_slice() else { return None };
            *number = Some(position.parse().ok()?);
        }
        Some(days)
    }
}

fn weekday(text: &str) -> Option<Weekday> {
    (0..7).filter_map(|i| Weekday::from_monday_zero_offset(i).ok()).find(|day| zones::weekday(*day) == text)
}

/// Each weekday once, unless one has a number.
fn plain(days: &[(Option<i8>, Weekday)]) -> Option<Vec<Weekday>> {
    let mut days: Vec<Weekday> =
        days.iter().map(|(number, day)| number.is_none().then_some(*day)).collect::<Option<_>>()?;
    days.sort_unstable_by_key(|day| day.to_monday_zero_offset());
    days.dedup();
    Some(days)
}

/// Such as the second Tuesday. A fifth weekday that skips the months without
/// one is not something this app can repeat.
fn in_month(rule: &mut Recurrence, days: &[(Option<i8>, Weekday)], first: Date) -> Option<()> {
    let [(Some(number), day)] = days else { return None };
    rule.by_weekday = true;
    rule.last = *number == LAST && first.day() <= 28;
    let fits = match *number {
        LAST => is_last_of_its_weekday(first),
        1..=4 => rule.nth(first) == *number,
        _ => false,
    };
    (fits && first.weekday() == *day).then_some(())
}

/// Weeks that begin on another day than Monday only matter when that puts two
/// of the days into different weeks.
fn same_weeks(days: &[Weekday], first: Weekday, week_start: Weekday) -> bool {
    let distance = |start: Weekday, day: &Weekday| day.since(start) - first.since(start);
    days.iter().all(|day| distance(week_start, day) == distance(Weekday::Monday, day))
}

/// The last date on which an appearance may still start.
fn last_date(until: &str, start: DateTime, zone: Option<&str>) -> Option<Date> {
    if let Some(date) = read::day(until) {
        return Some(date);
    }
    let (until, utc) = read::clock(until)?;
    let Some(zone) = zone else { return Some(until.date()) };
    let zone = TimeZone::get(zone).ok()?;
    let until = if utc { TimeZone::UTC } else { zone.clone() }.to_timestamp(until).ok()?;
    let date = zone.to_datetime(until).date();
    let there = zone.to_timestamp(date.to_datetime(start.time())).ok()?;
    Some(if there > until { add_days(date, -1) } else { date })
}
