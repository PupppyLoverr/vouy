use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, ZonedDateTime};

/// Now, cut to whole milliseconds so that a value survives a round trip.
pub fn now() -> Timestamp {
    Timestamp::from_millisecond(Timestamp::now().as_millisecond()).unwrap_or_else(|_| Timestamp::now())
}

pub fn local_zone() -> TimeZone {
    crate::brand::env("TZ").and_then(|name| TimeZone::get(&name).ok()).unwrap_or_else(TimeZone::system)
}

pub fn zone_name(zone: &TimeZone) -> String {
    zone.iana_name().unwrap_or("UTC").to_string()
}

pub fn today() -> Date {
    ZonedDateTime::new(Timestamp::now(), local_zone()).date()
}

/// What the clock on the wall says.
pub fn local_now() -> DateTime {
    ZonedDateTime::new(Timestamp::now(), local_zone()).datetime()
}

pub fn local(at: Timestamp) -> ZonedDateTime {
    at.to_zoned_datetime(local_zone())
}

pub fn add_days(date: Date, days: i64) -> Date {
    date.saturating_add(days.days())
}

pub fn week_start(date: Date, first: Weekday) -> Date {
    let back = date.weekday().since(first);
    add_days(date, -i64::from(back))
}

/// "Today", "Tomorrow", "Fri", "12 Mar", for due dates.
pub fn friendly_date(date: Date, today: Date) -> String {
    let days = today.until(date).map_or(0, |s| s.get_days());
    match days {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        2..=6 => date.strftime("%A").to_string(),
        _ if date.year() == today.year() => date.strftime("%-d %b").to_string(),
        _ => date.strftime("%-d %b %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn finds_the_first_day_of_a_week() {
        let thursday = date(2026, 12, 24);
        assert_eq!(week_start(thursday, Weekday::Monday), date(2026, 12, 21));
        assert_eq!(week_start(thursday, Weekday::Sunday), date(2026, 12, 20));
        assert_eq!(week_start(date(2026, 12, 21), Weekday::Monday), date(2026, 12, 21));
    }

    #[test]
    fn dates_read_naturally() {
        let today = date(2026, 12, 24);
        assert_eq!(friendly_date(today, today), "Today");
        assert_eq!(friendly_date(date(2026, 12, 25), today), "Tomorrow");
        assert_eq!(friendly_date(date(2026, 12, 23), today), "Yesterday");
        assert_eq!(friendly_date(date(2026, 12, 27), today), "Sunday");
        assert_eq!(friendly_date(date(2027, 3, 2), today), "2 Mar 2027");
    }
}
