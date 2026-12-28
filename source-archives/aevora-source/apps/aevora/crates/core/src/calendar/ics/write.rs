use super::{rule, zones};
use crate::brand;
use crate::calendar::event::{Change, Event, Reminder, When};
use crate::calendar::recur::{REMINDER_HOUR, Series, appearance, plain_when};
use crate::projects::Tint;
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use std::collections::BTreeMap;

const LINE: usize = 75;

/// Text in lines of at most 75 bytes, as calendar files need it.
#[derive(Default)]
pub struct Out(String);

impl Out {
    pub fn line(&mut self, text: &str) {
        let mut used = 0;
        for c in text.chars() {
            if used + c.len_utf8() > LINE {
                self.0.push_str("\r\n ");
                used = 1;
            }
            self.0.push(c);
            used += c.len_utf8();
        }
        if !text.is_empty() {
            self.0.push_str("\r\n");
        }
    }

    fn text(&mut self, name: &str, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut value = String::with_capacity(text.len());
        for c in text.replace("\r\n", "\n").chars() {
            match c {
                '\n' => value.push_str("\\n"),
                '\\' | ';' | ',' => value.extend(['\\', c]),
                c if c.is_control() && c != '\t' => {}
                c => value.push(c),
            }
        }
        self.line(&format!("{name}:{value}"));
    }
}

pub fn clock(at: DateTime) -> String {
    at.strftime("%Y%m%dT%H%M%S").to_string()
}

pub fn day(date: Date) -> String {
    date.strftime("%Y%m%d").to_string()
}

pub fn moment(at: Timestamp) -> String {
    format!("{}Z", clock(TimeZone::UTC.to_datetime(at)))
}

/// The name to write for the zone of an event. `None` means that its times are
/// written in UTC.
fn zone_name(zone: &TimeZone) -> Option<&str> {
    zone.iana_name().filter(|name| !matches!(*name, "UTC" | "Etc/UTC"))
}

fn time(name: &str, at: DateTime, zone: &TimeZone) -> String {
    match zone_name(zone) {
        Some(zone) => format!("{name};TZID={zone}:{}", clock(at)),
        None => format!("{name}:{}", zone.to_timestamp(at).map_or_else(|_| clock(at), moment)),
    }
}

/// A property that holds the start of an appearance.
fn start(name: &str, when: &When) -> String {
    match when {
        When::Day { first, .. } => format!("{name};VALUE=DATE:{}", day(*first)),
        When::Time { start, .. } => time(name, *start, &when.zone()),
    }
}

pub fn calendar(events: &[Event]) -> String {
    let mut out = Out::default();
    out.line("BEGIN:VCALENDAR");
    out.line("VERSION:2.0");
    out.line(&format!("PRODID:-//{0}//{0} {1}//EN", brand::NAME, brand::VERSION));
    out.line("CALSCALE:GREGORIAN");
    let mut zones: BTreeMap<String, (TimeZone, Timestamp)> = BTreeMap::new();
    let changed = events.iter().flat_map(|e| e.changes.values()).filter_map(|change| match change {
        Change::Edit { when, .. } => Some(when),
        Change::Skip => None,
    });
    for when in events.iter().map(|e| &e.when).chain(changed) {
        let zone = when.zone();
        if let (When::Time { start, .. }, Some(name)) = (when, zone_name(&zone)) {
            let at = zone.to_timestamp(*start).unwrap_or(Timestamp::UNIX_EPOCH);
            let first = zones.entry(name.into()).or_insert_with(|| (zone.clone(), at));
            first.1 = first.1.min(at);
        }
    }
    for (name, (zone, start)) in &zones {
        zones::write(&mut out, name, zone, *start);
    }
    for event in events {
        write_event(&mut out, event);
    }
    out.line("END:VCALENDAR");
    out.0
}

fn write_event(out: &mut Out, event: &Event) {
    let series = Series::of(event);
    let first = series.first_date();
    let Some(rule) = event.repeats.as_ref().filter(|_| !series.is_single()) else {
        if let Some(single) = appearance(event, first) {
            entry(out, &single, &[]);
        }
        return;
    };
    let Some(when) = plain_when(event, first) else { return };
    let mut more = vec![format!("RRULE:{}", rule::write(rule, event))];
    let changes = || event.changes.iter().filter(|(key, _)| series.contains(**key));
    for (key, change) in changes() {
        if let (Change::Skip, Some(when)) = (change, plain_when(event, *key)) {
            more.push(start("EXDATE", &when));
        }
    }
    entry(out, &Event { when, ..event.clone() }, &more);
    for (key, _) in changes() {
        if let (Some(changed), Some(plain)) = (appearance(event, *key), plain_when(event, *key)) {
            entry(out, &changed, &[start("RECURRENCE-ID", &plain)]);
        }
    }
}

fn entry(out: &mut Out, event: &Event, more: &[String]) {
    out.line("BEGIN:VEVENT");
    out.line(&format!("UID:{}@{}", event.id, brand::SLUG));
    out.line(&format!("DTSTAMP:{}", moment(event.updated)));
    out.line(&format!("CREATED:{}", moment(event.created)));
    out.line(&format!("LAST-MODIFIED:{}", moment(event.updated)));
    out.line(&format!("SEQUENCE:{}", event.rev.min(i32::MAX as u64)));
    out.line(&start("DTSTART", &event.when));
    match &event.when {
        When::Day { first, last } => {
            out.line(&format!("DTEND;VALUE=DATE:{}", day(crate::time::add_days(*last.max(first), 1))));
        }
        When::Time { start, end, .. } if end > start => out.line(&time("DTEND", *end, &event.when.zone())),
        When::Time { .. } => {}
    }
    more.iter().for_each(|line| out.line(line));
    out.text("SUMMARY", &event.title);
    out.text("DESCRIPTION", &event.description);
    out.text("LOCATION", &event.location);
    if event.color != Tint::Neutral {
        out.line(&format!("COLOR:{}", event.color.label().to_lowercase()));
    }
    let mut reminders = event.reminders.clone();
    reminders.sort_unstable();
    reminders.dedup();
    for Reminder(minutes) in reminders {
        let base = if event.when.is_all_day() { i64::from(REMINDER_HOUR) * 60 } else { 0 };
        let from_start = base - i64::from(minutes);
        let sign = if from_start < 0 { "-" } else { "" };
        out.line("BEGIN:VALARM");
        out.line("ACTION:DISPLAY");
        out.text("DESCRIPTION", if event.title.is_empty() { "Reminder" } else { &event.title });
        out.line(&format!("TRIGGER:{sign}PT{}M", from_start.abs()));
        out.line("END:VALARM");
    }
    out.line("END:VEVENT");
}
