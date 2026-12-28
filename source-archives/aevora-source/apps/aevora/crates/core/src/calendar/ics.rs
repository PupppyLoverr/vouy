mod read;
mod rule;
mod write;
mod zones;

use super::event::Event;
use jiff::tz::TimeZone;

#[derive(Debug, Default)]
pub struct IcsImport {
    pub events: Vec<Event>,
    /// What could not be taken over, in plain words.
    pub skipped: Vec<String>,
}

/// Writes events as an iCalendar file that other calendars can read. Times name
/// their zone and the file carries the rules of each zone, so that a repeating
/// event follows the same clock changes elsewhere. Times in UTC are written as
/// such.
pub fn export(events: &[Event]) -> String {
    write::calendar(events)
}

/// Reads the events of an iCalendar file. Times without a zone are times in the
/// zone the file names, or else in the zone of this computer.
pub fn import(text: &str) -> Result<IcsImport, String> {
    import_bytes(text.as_bytes(), &crate::time::local_zone())
}

/// Like `import`, for a file as it is on disk: some programs break lines in the
/// middle of a letter, which is then not text until the lines are joined.
pub fn import_bytes(bytes: &[u8], local: &TimeZone) -> Result<IcsImport, String> {
    read::calendar(bytes, local)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::event::{Change, Reminder, When};
    use crate::calendar::recur::{Ends, Frequency, Recurrence, occurrences};
    use crate::projects::Tint;
    use jiff::civil::{Date, Weekday, date};
    use std::time::{Duration, Instant};

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    fn timed(start: &str, end: &str, zone: &str) -> When {
        When::Time { start: start.parse().unwrap(), end: end.parse().unwrap(), zone: zone.into() }
    }

    fn all_day(first: &str, last: &str) -> When {
        When::Day { first: first.parse().unwrap(), last: last.parse().unwrap() }
    }

    fn day(text: &str) -> Date {
        text.parse().unwrap()
    }

    /// Reads events as a computer in Berlin would.
    fn read(body: &str) -> IcsImport {
        let text = format!("BEGIN:VCALENDAR\nVERSION:2.0\n{body}\nEND:VCALENDAR\n");
        import_bytes(text.as_bytes(), &zone("Europe/Berlin")).unwrap()
    }

    fn vevent(body: &str) -> String {
        format!("BEGIN:VEVENT\nUID:1\nSUMMARY:Lunch\n{body}\nEND:VEVENT")
    }

    fn one(body: &str) -> Event {
        let mut read = read(&vevent(body));
        assert_eq!((read.events.len(), &read.skipped), (1, &Vec::new()), "{body}");
        read.events.remove(0)
    }

    fn refused(body: &str) -> (usize, String) {
        let read = read(&vevent(body));
        (read.events.len(), read.skipped.join(" "))
    }

    fn keys(event: &Event, from: &str, to: &str) -> Vec<String> {
        let found = occurrences(event, day(from), day(to), &event.when.zone());
        found.iter().map(|o| o.key.to_string()).collect()
    }

    type Shown = (String, String, jiff::Timestamp, jiff::Timestamp, bool);

    fn shown(events: &[Event], view: &str) -> Vec<Shown> {
        let found = events.iter().flat_map(|e| occurrences(e, date(2020, 1, 1), date(2032, 1, 1), &zone(view)));
        let mut out: Vec<Shown> =
            found.map(|o| (o.title, o.location, o.start.timestamp(), o.end.timestamp(), o.all_day)).collect();
        out.sort();
        out
    }

    fn samples() -> Vec<Event> {
        let monthly = Recurrence::new(Frequency::Monthly);
        let edit = |when: When, title: Option<&str>| Change::Edit {
            when,
            title: title.map(String::from),
            description: None,
            location: Some("Café “Süd”, Straße 1; hinten".into()),
        };
        let mut weekly =
            Event::new("Team; plan, \\ review", timed("2026-02-23T09:00", "2026-02-23T10:30", "America/New_York"));
        weekly.description = "First line\nSecond line: äöü €, 日本語 and a rather long text that has to be folded more than once 🎉🎉🎉🎉🎉🎉 because it goes on and on".into();
        weekly.repeats = Some(Recurrence {
            interval: 2,
            weekdays: vec![Weekday::Monday, Weekday::Thursday],
            ends: Ends::On { date: day("2026-12-31") },
            ..Recurrence::new(Frequency::Weekly)
        });
        weekly.changes.insert(day("2026-02-26"), Change::Skip);
        weekly.changes.insert(
            day("2026-03-09"),
            edit(timed("2026-03-10T15:00", "2026-03-10T16:00", "Europe/Berlin"), Some("Moved")),
        );
        weekly.changes.insert(day("2026-03-12"), edit(all_day("2026-03-12", "2026-03-13"), None));
        weekly.reminders = vec![Reminder(0), Reminder(15), Reminder(1440)];
        weekly.color = Tint::Teal;
        let mut trip = Event::new("Trip", all_day("2026-03-07", "2026-03-09"));
        trip.repeats = Some(Recurrence { ends: Ends::After { count: 3 }, ..Recurrence::new(Frequency::Yearly) });
        trip.reminders = vec![Reminder(0), Reminder(540), Reminder(900)];
        let mut last = Event::new("Last Friday", timed("2027-01-29T18:00", "2027-01-30T01:00", "Australia/Lord_Howe"));
        last.repeats = Some(Recurrence { by_weekday: true, ends: Ends::After { count: 9 }, ..monthly.clone() });
        let mut thanks = Event::new("Thanksgiving", all_day("2026-11-26", "2026-11-26"));
        thanks.repeats = Some(Recurrence { by_weekday: true, interval: 12, ..monthly.clone() });
        let mut end = Event::new("Month end", timed("2026-01-31T12:00", "2026-01-31T12:00", "UTC"));
        end.repeats = Some(monthly);
        let night = Event::new("Night", timed("2026-10-24T23:00", "2026-10-25T06:00", "Europe/Berlin"));
        vec![weekly, trip, last, thanks, end, night]
    }

    #[test]
    fn events_survive_an_export_and_an_import() {
        let before = samples();
        let text = export(&before);
        let read = import(&text).unwrap();
        assert_eq!(read.skipped, [""; 0]);
        for (before, after) in before.iter().zip(&read.events) {
            let expected =
                Event { id: after.id.clone(), created: after.created, updated: after.updated, ..before.clone() };
            assert_eq!(after, &expected);
        }
        assert_eq!(read.events.len(), before.len());
        for view in ["Europe/Berlin", "America/New_York", "Asia/Kolkata"] {
            assert_eq!(shown(&read.events, view), shown(&before, view));
        }
    }

    #[test]
    fn exported_lines_are_short_and_whole() {
        let text = export(&samples());
        assert!(text.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n") && text.ends_with("END:VCALENDAR\r\n"));
        assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
        assert!(text.split("\r\n").all(|line| line.len() <= 75));
        assert!(text.split("\r\n").any(|line| line.len() > 70 && line.starts_with(' ')));
        let joined = text.replace("\r\n ", "");
        for line in [
            "SUMMARY:Team\\; plan\\, \\\\ review",
            "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TH;WKST=MO;UNTIL=20261231T140000Z",
            "DTSTART;TZID=America/New_York:20260223T090000",
            "EXDATE;TZID=America/New_York:20260226T090000",
            "RECURRENCE-ID;TZID=America/New_York:20260309T090000",
            "DTSTART;TZID=Europe/Berlin:20260310T150000",
            "DTEND;VALUE=DATE:20260310",
            "RRULE:FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=7;COUNT=3",
            "RRULE:FREQ=MONTHLY;BYDAY=-1FR;COUNT=9",
            "RRULE:FREQ=MONTHLY;INTERVAL=12;BYDAY=4TH",
            "DTSTART:20260131T120000Z",
            "TRIGGER:-PT15M",
            "TRIGGER:PT540M",
            "TRIGGER:-PT360M",
        ] {
            assert!(joined.contains(&format!("\r\n{line}\r\n")), "{line}");
        }
    }

    #[test]
    fn a_file_carries_the_rules_of_its_zones() {
        let definition = |name: &str, start: &str| {
            let text = export(&[Event::new("x", timed(start, start, name))]);
            let from = text.find("BEGIN:VTIMEZONE").unwrap();
            text[from..text.find("BEGIN:VEVENT").unwrap()].replace("\r\n ", "").replace("\r\n", "\n")
        };
        assert_eq!(
            definition("America/New_York", "2026-07-01T09:00"),
            "BEGIN:VTIMEZONE\nTZID:America/New_York\n\
             BEGIN:DAYLIGHT\nDTSTART:20260308T020000\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nTZNAME:EDT\n\
             RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\nEND:DAYLIGHT\n\
             BEGIN:STANDARD\nDTSTART:20261101T020000\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nTZNAME:EST\n\
             RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\nEND:STANDARD\nEND:VTIMEZONE\n"
        );
        let old = definition("America/New_York", "2000-07-01T09:00");
        assert!(old.contains("RRULE:FREQ=YEARLY;BYMONTH=4;BYDAY=1SU;UNTIL=20060402T070000Z"), "{old}");
        assert!(old.contains("RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU;UNTIL=20061029T060000Z"), "{old}");
        let howe = definition("Australia/Lord_Howe", "2026-07-01T09:00");
        assert!(howe.contains("TZOFFSETFROM:+1030\nTZOFFSETTO:+1100"), "{howe}");
        assert_eq!(definition("Asia/Kolkata", "2026-07-01T09:00").matches("BEGIN:").count(), 2);
        assert!(definition("Africa/Casablanca", "2019-07-01T09:00").contains("RDATE:20210411T030000,"));
        assert!(
            !export(&[Event::new("x", timed("2026-07-01T09:00", "2026-07-01T09:00", "UTC"))]).contains("VTIMEZONE")
        );
    }

    #[test]
    fn nothing_is_written_for_a_series_of_one_that_was_changed_but_the_change() {
        let mut single = Event::new("Once", timed("2026-03-01T09:00", "2026-03-01T10:00", "Europe/Berlin"));
        single.repeats = Some(Recurrence { ends: Ends::After { count: 1 }, ..Recurrence::new(Frequency::Daily) });
        let when = timed("2026-03-02T09:00", "2026-03-02T10:00", "Europe/Berlin");
        let change = Change::Edit { when: when.clone(), title: None, description: None, location: None };
        single.changes.insert(day("2026-03-01"), change);
        let read = import(&export(&[single])).unwrap().events;
        assert_eq!((read.len(), &read[0].when, &read[0].repeats), (1, &when, &None));
    }

    #[test]
    fn reads_a_google_export() {
        let read = read(
            "PRODID:-//Google Inc//Google Calendar 70.9054//EN\nX-WR-TIMEZONE:America/New_York\n\
             BEGIN:VEVENT\nDTSTART:20260115T140000Z\nDTEND:20260115T150000Z\nUID:a@google.com\nSUMMARY:Call\nEND:VEVENT\n\
             BEGIN:VEVENT\nDTSTART;TZID=America/New_York:20260105T090000\nDTEND;TZID=America/New_York:20260105T093000\n\
             RRULE:FREQ=WEEKLY;WKST=SU;UNTIL=20260320T035959Z;BYDAY=MO,TH\n\
             EXDATE;TZID=America/New_York:20260108T090000\nUID:b@google.com\nSUMMARY:Standup\n\
             BEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-P0DT0H10M0S\nEND:VALARM\nEND:VEVENT\n\
             BEGIN:VEVENT\nDTSTART;TZID=America/New_York:20260113T110000\nDTEND;TZID=America/New_York:20260113T113000\n\
             UID:b@google.com\nRECURRENCE-ID;TZID=America/New_York:20260112T090000\nSUMMARY:Standup\nEND:VEVENT\n\
             BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260704\nDTEND;VALUE=DATE:20260705\nRRULE:FREQ=YEARLY\nUID:c@google.com\n\
             SUMMARY:Holiday\nEND:VEVENT",
        );
        assert_eq!(read.skipped, [""; 0]);
        let [call, standup, holiday] = read.events.as_slice() else { panic!("{:?}", read.events) };
        assert_eq!(call.when, timed("2026-01-15T09:00", "2026-01-15T10:00", "America/New_York"));
        assert_eq!(standup.reminders, [Reminder(10)]);
        assert_eq!(standup.repeats.as_ref().unwrap().ends, Ends::On { date: day("2026-03-19") });
        let found = occurrences(standup, day("2026-01-01"), day("2026-01-20"), &zone("America/New_York"));
        let starts: Vec<String> = found.iter().map(|o| o.start.strftime("%d %H:%M").to_string()).collect();
        assert_eq!(starts, ["05 09:00", "13 11:00", "15 09:00", "19 09:00"]);
        assert_eq!(keys(holiday, "2026-01-01", "2028-01-01"), ["2026-07-04", "2027-07-04"]);
    }

    #[test]
    fn reads_an_outlook_export() {
        let read = read(
            "PRODID:-//Microsoft Corporation//Outlook 16.0 MIMEDIR//EN\r\n\
             BEGIN:VEVENT\r\nDTSTART;TZID=\"W. Europe Standard Time\":20260113T090000\r\n\
             DTEND;TZID=\"W. Europe Standard Time\":20260113T100000\r\nUID:1\r\n\
             RRULE:FREQ=MONTHLY;COUNT=3;BYDAY=TU;BYSETPOS=2\r\nSUMMARY;LANGUAGE=de:Bes\r\n prechung\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nDTSTART;TZID=Eastern Standard Time:20260301T000000\r\nDTEND;TZID=Eastern Standard Time:20260303T000000\r\n\
             X-MICROSOFT-CDO-ALLDAYEVENT:TRUE\r\nUID:2\r\nSUMMARY:Fair\r\nEND:VEVENT",
        );
        assert_eq!(read.skipped, [""; 0]);
        let [meeting, fair] = read.events.as_slice() else { panic!("{:?}", read.events) };
        assert_eq!(
            (&meeting.title[..], &meeting.when),
            ("Besprechung", &timed("2026-01-13T09:00", "2026-01-13T10:00", "Europe/Berlin"))
        );
        assert_eq!(keys(meeting, "2026-01-01", "2027-01-01"), ["2026-01-13", "2026-02-10", "2026-03-10"]);
        assert_eq!(fair.when, all_day("2026-03-01", "2026-03-02"));
    }

    #[test]
    fn reads_an_apple_export() {
        let read = read(
            "BEGIN:VTIMEZONE\nTZID:Europe/Berlin\nBEGIN:DAYLIGHT\nTZOFFSETFROM:+0100\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\n\
             DTSTART:19810329T020000\nTZNAME:MESZ\nTZOFFSETTO:+0200\nEND:DAYLIGHT\nEND:VTIMEZONE\n\
             BEGIN:VEVENT\nUID:1\nDTSTART;TZID=Europe/Berlin:20261126T180000\nDURATION:PT2H\nSUMMARY:Dinner\n\
             RRULE:FREQ=YEARLY;INTERVAL=1;BYMONTH=11;BYDAY=4TH\nURL;VALUE=URI:https://example.org/x\n\
             BEGIN:VALARM\nACTION:NONE\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z\nEND:VALARM\nEND:VEVENT\n\
             BEGIN:VEVENT\nUID:2\nDTSTART;VALUE=DATE:20260412\nDTEND;VALUE=DATE:20260413\nSUMMARY:Birthday\n\
             BEGIN:VALARM\nTRIGGER:-PT15H\nACTION:DISPLAY\nEND:VALARM\n\
             BEGIN:VALARM\nTRIGGER:PT9H\nACTION:DISPLAY\nEND:VALARM\nEND:VEVENT",
        );
        assert_eq!(read.skipped, [""; 0]);
        let [dinner, birthday] = read.events.as_slice() else { panic!("{:?}", read.events) };
        assert_eq!(dinner.when, timed("2026-11-26T18:00", "2026-11-26T20:00", "Europe/Berlin"));
        assert_eq!(keys(dinner, "2026-01-01", "2029-01-01"), ["2026-11-26", "2027-11-25", "2028-11-23"]);
        assert_eq!((&dinner.description[..], dinner.reminders.len()), ("https://example.org/x", 0));
        assert_eq!(birthday.reminders, [Reminder(0), Reminder(1440)]);
    }

    #[test]
    fn a_letter_split_by_a_line_break_is_joined_again() {
        let mut bytes = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260101T100000Z\r\nSUMMARY:Caf\xC3\r\n \xA9\r\nEND:VEVENT\r\nEND:VCALENDAR".to_vec();
        assert_eq!(import_bytes(&bytes, &TimeZone::UTC).unwrap().events[0].title, "Café");
        bytes.splice(0..0, *b"\xEF\xBB\xBF");
        assert_eq!(import_bytes(&bytes, &TimeZone::UTC).unwrap().events.len(), 1);
    }

    #[test]
    fn lengths_count_days_on_the_calendar_and_hours_on_the_clock() {
        let ends = |duration: &str| {
            let event = one(&format!("DTSTART;TZID=Europe/Berlin:20260328T120000\nDURATION:{duration}"));
            event.when
        };
        assert_eq!(ends("P1D"), timed("2026-03-28T12:00", "2026-03-29T12:00", "Europe/Berlin"));
        assert_eq!(ends("PT24H"), timed("2026-03-28T12:00", "2026-03-29T13:00", "Europe/Berlin"));
        assert_eq!(ends("P1W"), timed("2026-03-28T12:00", "2026-04-04T12:00", "Europe/Berlin"));
        assert_eq!(one("DTSTART;VALUE=DATE:20260328\nDURATION:P3D").when, all_day("2026-03-28", "2026-03-30"));
        assert_eq!(one("DTSTART;VALUE=DATE:20260328").when, all_day("2026-03-28", "2026-03-28"));
        assert_eq!(
            one("DTSTART;VALUE=DATE:20260328\nDTEND;VALUE=DATE:20260328").when,
            all_day("2026-03-28", "2026-03-28")
        );
        assert_eq!(one("DTSTART:20260328T120000").when, timed("2026-03-28T12:00", "2026-03-28T12:00", "Europe/Berlin"));
    }

    #[test]
    fn an_end_in_another_zone_or_in_utc_is_the_same_moment() {
        let flight = one("DTSTART;TZID=Europe/Berlin:20260601T100000\nDTEND;TZID=America/New_York:20260601T130000");
        assert_eq!(flight.when, timed("2026-06-01T10:00", "2026-06-01T19:00", "Europe/Berlin"));
        assert_eq!(
            one("DTSTART:20260601T100000Z\nDTEND:20260601T110000Z").when,
            timed("2026-06-01T10:00", "2026-06-01T11:00", "UTC")
        );
    }

    #[test]
    fn the_last_date_is_read_in_the_zone_of_the_start() {
        let until = |start: &str, until: &str| {
            let event = one(&format!("DTSTART{start}\nRRULE:FREQ=DAILY;UNTIL={until}"));
            keys(&event, "2026-01-01", "2027-01-01").last().cloned().unwrap()
        };
        let new_york = ";TZID=America/New_York:20260302T210000";
        assert_eq!(until(new_york, "20260311T010000Z"), "2026-03-10");
        assert_eq!(until(new_york, "20260311T005959Z"), "2026-03-09");
        assert_eq!(until(new_york, "20260310T210000"), "2026-03-10");
        assert_eq!(until(new_york, "20260310"), "2026-03-10");
        assert_eq!(until(";VALUE=DATE:20260302", "20260310"), "2026-03-10");
        assert_eq!(until(";VALUE=DATE:20260302", "20260310T000000Z"), "2026-03-10");
    }

    #[test]
    fn the_last_date_counts_when_the_clocks_change_on_it() {
        let last = |start: &str, until: &str| {
            let event = one(&format!("DTSTART;TZID=Europe/Berlin:{start}T023000\nRRULE:FREQ=DAILY;UNTIL={until}"));
            keys(&event, "2026-01-01", "2027-01-01").last().cloned().unwrap()
        };
        assert_eq!(last("20261023", "20261025T011500Z"), "2026-10-25");
        assert_eq!(last("20261023", "20261025T002959Z"), "2026-10-24");
        assert_eq!(last("20260327", "20260329T013000Z"), "2026-03-29");
        assert_eq!(last("20260327", "20260329T010000Z"), "2026-03-28");
    }

    #[test]
    fn whole_days_written_as_times_end_and_skip_on_the_right_date() {
        for (zone, until, skip, expected) in [
            ("W. Europe Standard Time", "20260108T230000Z", "20260106T230000Z", ["05", "06", "08", "09"]),
            ("Eastern Standard Time", "20260109T045959Z", "20260107T050000Z", ["05", "06", "08", ""]),
        ] {
            let read = one(&format!(
                "DTSTART;TZID={zone}:20260105T000000\nDTEND;TZID={zone}:20260106T000000\nEXDATE:{skip}\n\
                 RRULE:FREQ=DAILY;UNTIL={until}\nX-MICROSOFT-CDO-ALLDAYEVENT:TRUE"
            ));
            assert_eq!(read.when, all_day("2026-01-05", "2026-01-05"));
            let days: Vec<String> = keys(&read, "2026-01-01", "2026-02-01").iter().map(|k| k[8..].into()).collect();
            assert_eq!(days, expected.into_iter().filter(|d| !d.is_empty()).collect::<Vec<_>>(), "{zone}");
        }
    }

    #[test]
    fn times_without_a_zone_are_in_the_zone_of_the_start() {
        let series = "DTSTART;TZID=America/New_York:20260105T030000\nDTEND:20260105T040000\nRRULE:FREQ=DAILY;COUNT=4\n\
                      EXDATE:20260106T030000";
        let change = "RECURRENCE-ID:20260107T030000\nDTSTART;TZID=America/New_York:20260107T050000";
        let read = read(&format!("{}\n{}", vevent(series), vevent(change)));
        assert_eq!(read.skipped, [""; 0]);
        assert_eq!(read.events[0].when, timed("2026-01-05T03:00", "2026-01-05T04:00", "America/New_York"));
        let found = occurrences(&read.events[0], day("2026-01-01"), day("2026-02-01"), &zone("America/New_York"));
        let starts: Vec<String> = found.iter().map(|o| o.start.strftime("%d %H:%M").to_string()).collect();
        assert_eq!(starts, ["05 03:00", "07 05:00", "08 03:00"]);
    }

    #[test]
    fn a_date_in_the_second_of_two_equal_hours_is_on_the_right_day() {
        let event = one("DTSTART;TZID=Australia/Lord_Howe:20260403T014500\nRRULE:FREQ=DAILY;COUNT=4\n\
                         EXDATE:20260404T151500Z");
        assert_eq!(keys(&event, "2026-04-01", "2026-05-01"), ["2026-04-03", "2026-04-04", "2026-04-06"]);
    }

    #[test]
    fn a_length_on_the_day_of_a_clock_change_is_right_on_the_other_days() {
        let end = |body: &str| match one(&format!("DTSTART;TZID={body}")).when {
            When::Time { end, .. } => end.to_string(),
            When::Day { .. } => String::new(),
        };
        assert_eq!(end("Europe/Berlin:20260329T010000\nDURATION:PT2H"), "2026-03-29T04:00:00");
        assert_eq!(end("Europe/Berlin:20260329T010000\nDURATION:PT2H\nRRULE:FREQ=DAILY"), "2026-03-29T03:00:00");
        assert_eq!(end("America/New_York:20261101T014500\nDURATION:PT30M"), "2026-11-01T02:15:00");
        assert_eq!(end("America/New_York:20261101T014500\nDTEND:20261101T061500Z"), "2026-11-01T02:15:00");
    }

    #[test]
    fn a_date_that_a_newer_series_excludes_stays_out() {
        let series = "SEQUENCE:3\nDTSTART;VALUE=DATE:20240701\nRRULE:FREQ=WEEKLY;COUNT=3\nEXDATE;VALUE=DATE:20240708";
        let change = |sequence: u32| {
            let old = "RECURRENCE-ID;VALUE=DATE:20240708\nDTSTART;VALUE=DATE:20240709";
            let read = read(&format!("{}\n{}", vevent(&format!("SEQUENCE:{sequence}\n{old}")), vevent(series)));
            shown(&read.events, "UTC").len()
        };
        assert_eq!((change(2), change(3)), (2, 3));
    }

    #[test]
    fn a_rule_that_is_there_twice_counts_once() {
        let event = one("DTSTART:20260105T100000Z\nRRULE:FREQ=WEEKLY;BYDAY=TH,MO,MO,TH\n\
                         RRULE:FREQ=WEEKLY;BYDAY=TH,MO,MO,TH");
        assert_eq!(event.repeats.unwrap().weekdays, [Weekday::Monday, Weekday::Thursday]);
    }

    #[test]
    fn what_is_not_kept_is_named() {
        let read = read(
            "BEGIN:VEVENT\nDTSTART:20260105T100000Z\nEXDATE:x,y\nATTENDEE:mailto:a@example.org\n\
                         ATTACH:https://example.org\nEND:VEVENT\nBEGIN:VTODO\nEND:VTODO",
        );
        assert_eq!(
            read.skipped,
            [
                "Not all dates of an event without a title could be read.",
                "To-dos and journal entries are not events. Left out: 1.",
                "Guests, attachments and categories are not kept. Events that had some: 1."
            ]
        );
    }

    #[test]
    fn rules_are_read_exactly_or_not_at_all() {
        let start = "DTSTART;TZID=Europe/Berlin:20270126T090000";
        for (rule, text) in [
            ("FREQ=DAILY;INTERVAL=3;COUNT=4", "Every 3 days, 4 times"),
            ("FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR", "Every week on Mon, Tue, Wed, Thu and Fri"),
            ("FREQ=WEEKLY", "Every week on Tue"),
            ("FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=TU,TH", "Every 2 weeks on Tue and Thu"),
            ("FREQ=WEEKLY;BYDAY=TU;BYHOUR=9;BYMINUTE=0", "Every week on Tue"),
            ("FREQ=MONTHLY;BYMONTHDAY=26", "Every month on the 26th"),
            ("FREQ=MONTHLY;BYDAY=4TU", "Every month on the fourth Tuesday"),
            ("FREQ=MONTHLY;BYDAY=-1TU", "Every month on the last Tuesday"),
            ("FREQ=MONTHLY;BYDAY=TU;BYSETPOS=-1", "Every month on the last Tuesday"),
            ("FREQ=YEARLY;BYMONTH=1;BYMONTHDAY=26", "Every year on 26 Jan"),
            ("FREQ=YEARLY;INTERVAL=2;BYMONTH=1;BYDAY=-1TU", "Every 2 years on the last Tuesday of January"),
        ] {
            let event = one(&format!("{start}\nRRULE:{rule}"));
            assert_eq!(event.repeats.unwrap().describe(event.when.first_date()), text, "{rule}");
        }
        for rule in [
            "FREQ=HOURLY",
            "FREQ=DAILY;INTERVAL=0",
            "FREQ=DAILY;BYMONTH=1",
            "FREQ=DAILY;INTERVAL=2;BYDAY=TU",
            "FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=TU,SU",
            "FREQ=MONTHLY;BYMONTHDAY=1,15",
            "FREQ=MONTHLY;BYMONTHDAY=-1",
            "FREQ=MONTHLY;BYDAY=5TU",
            "FREQ=MONTHLY;BYDAY=2TU",
            "FREQ=MONTHLY;BYDAY=TU",
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            "FREQ=YEARLY;BYDAY=4TU",
            "FREQ=YEARLY;BYWEEKNO=4",
            "FREQ=YEARLY;BYMONTH=1,7",
            "FREQ=DAILY;COUNT=2;UNTIL=20270301",
            "FREQ=DAILY;FREQ=WEEKLY",
            "FREQ=WEEKLY;BYDAY=XX",
            "nonsense",
        ] {
            let read = read(&vevent(&format!("{start}\nRRULE:{rule}")));
            assert_eq!((read.events.len(), &read.events[0].repeats), (1, &None), "{rule}");
            assert_eq!(
                read.skipped,
                ["“Lunch” repeats in a way that is not supported here. Only its first date was added."]
            );
        }
    }

    #[test]
    fn dates_outside_the_rule_become_events_of_their_own() {
        let body = "DTSTART;TZID=Europe/Berlin:20260107T090000\nDTEND;TZID=Europe/Berlin:20260107T100000\n\
                    RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=3\nRDATE;TZID=Europe/Berlin:20260203T150000,20260204T150000\n\
                    EXDATE;TZID=Europe/Berlin:20260204T150000";
        let read = read(&vevent(body));
        assert_eq!(read.skipped, [""; 0]);
        let mut all: Vec<String> =
            shown(&read.events, "Europe/Berlin").iter().map(|o| o.2.to_string()[..16].to_string()).collect();
        all.sort();
        assert_eq!(all, ["2026-01-07T08:00", "2026-01-12T08:00", "2026-01-19T08:00", "2026-02-03T14:00"]);
    }

    #[test]
    fn changed_dates_without_their_series_are_kept() {
        let change = "DTSTART;TZID=Europe/Berlin:20260110T090000\nRECURRENCE-ID;TZID=Europe/Berlin:20260109T090000";
        let alone = read(&vevent(change));
        assert_eq!((alone.events.len(), alone.skipped.len()), (1, 0));
        let hourly = vevent("DTSTART;TZID=Europe/Berlin:20260108T090000\nRRULE:FREQ=HOURLY");
        let unsupported = read(&format!("{}\n{hourly}", vevent(change)));
        assert_eq!((unsupported.events.len(), unsupported.skipped.len()), (2, 1));
        let daily = "DTSTART;TZID=Europe/Berlin:20260108T090000\nRRULE:FREQ=DAILY;COUNT=3";
        let cancelled = "DTSTART:20260109T080000Z\nRECURRENCE-ID:20260109T080000Z\nSTATUS:CANCELLED";
        let read = read(&format!("{}\n{}", vevent(cancelled), vevent(daily)));
        assert_eq!(keys(&read.events[0], "2026-01-01", "2027-01-01"), ["2026-01-08", "2026-01-10"]);
    }

    #[test]
    fn an_unknown_zone_falls_back_and_says_so() {
        let start = |zone: &str| vevent(&format!("DTSTART;TZID={zone}:20260601T100000"));
        let unknown = read(&format!("{}\n{}", start("Mars/Olympus"), start("Mars/Olympus").replace("UID:1", "UID:2")));
        assert_eq!(unknown.events[0].when, timed("2026-06-01T10:00", "2026-06-01T10:00", "Europe/Berlin"));
        assert_eq!(
            unknown.skipped,
            ["The time zone “Mars/Olympus” is not known. Its times were read as times in Europe/Berlin."]
        );
        let named = |zone: &str| match &read(&start(zone)).events[0].when {
            When::Time { zone, .. } => zone.clone(),
            When::Day { .. } => String::new(),
        };
        assert_eq!(named("/mozilla.org/20050126_1/America/New_York"), "America/New_York");
        assert_eq!(named("\"tzone://Microsoft/Utc\""), "UTC");
        assert_eq!(named("Tokyo Standard Time"), "Asia/Tokyo");
        assert_eq!(named("america/new_york"), "America/New_York");
        assert_eq!(named("India Standard Time"), "Asia/Kolkata");
        let own = "BEGIN:VTIMEZONE\nTZID:Mine\nBEGIN:STANDARD\nDTSTART:19700101T000000\nTZOFFSETFROM:+0300\nTZOFFSETTO:+0300\nEND:STANDARD\nEND:VTIMEZONE\n";
        let fixed = read(&format!("{own}{}", start("Mine")));
        assert_eq!(fixed.skipped, [""; 0]);
        assert_eq!(shown(&fixed.events, "UTC")[0].2.to_string(), "2026-06-01T07:00:00Z");
    }

    #[test]
    fn broken_events_are_left_out_with_a_reason() {
        for (body, reason) in [
            ("LOCATION:Here", "it has no start"),
            ("DTSTART:20261301T100000Z", "its start cannot be read"),
            ("DTSTART:2026-01-01", "its start cannot be read"),
            ("DTSTART:2026é101", "its start cannot be read"),
            ("DTSTART:20260101T100000Z\nDTEND:20260101T090000Z", "it ends before it starts"),
            ("DTSTART;VALUE=DATE:20260105\nDTEND;VALUE=DATE:20260104", "it ends before it starts"),
            ("DTSTART:20260101T100000Z\nDURATION:-PT1H", "it ends before it starts"),
            ("DTSTART:20260101T100000Z\nDURATION:1 hour", "its length cannot be read"),
            ("DTSTART:20260101T100000Z\nDURATION:P999999999D", "it is too long"),
            ("DTSTART;VALUE=DATE:20260105\nDTEND:20260105T100000Z", "its start and its end do not fit together"),
        ] {
            assert_eq!(refused(body), (0, format!("“Lunch” was left out because {reason}.")), "{body}");
        }
        let fine = vevent("DTSTART:20260101T100000Z").replace("UID:1", "UID:2");
        let cut = vevent("DTSTART:20260101T100000Z").replace("\nEND:VEVENT", "");
        for text in [format!("{cut}\n{fine}"), format!("{fine}\n{cut}")] {
            let read = read(&text);
            assert_eq!((read.events.len(), read.skipped.len()), (1, 1), "{:?}", read.skipped);
        }
        for open in ["BEGIN:VTODO", "BEGIN:VTIMEZONE\nTZID:X\nBEGIN:STANDARD", "BEGIN:VCALENDAR"] {
            assert_eq!(read(&format!("{open}\n{fine}")).events.len(), 1, "{open}");
        }
        let (count, reason) = refused("DTSTART:20260101T100000Z\nSTATUS:CANCELLED");
        assert_eq!((count, &reason[..]), (0, "“Lunch” was cancelled and was left out."));
        assert_eq!(read("BEGIN:VTODO\nSUMMARY:x\nEND:VTODO").skipped.len(), 1);
    }

    #[test]
    fn files_that_are_not_calendars_are_refused() {
        for text in ["", "hello", "BEGIN:VCARD\nFN:A\nEND:VCARD", "\0\0\0", "BEGIN:VEVENT\nEND:VEVENT"] {
            assert_eq!(import(text).unwrap_err(), "This is not a calendar file.");
        }
        assert!(import(&"BEGIN:X\n".repeat(100_000)).is_err());
        assert!(import(&" ".repeat(read::MAX_BYTES + 1)).unwrap_err().contains("larger than 20 MB"));
        assert!(import("BEGIN:VCALENDAR\nEND:VCALENDAR").unwrap().events.is_empty());
    }

    #[test]
    fn long_texts_and_large_files_stay_within_limits() {
        let long = read(&vevent(&format!("DTSTART:20260101T100000Z\nDESCRIPTION:{}", "ä".repeat(200_000))));
        assert_eq!((long.events[0].description.chars().count(), long.skipped.len()), (100_000, 1));
        let begin = Instant::now();
        let many: String = (0..read::MAX_EVENTS + 5)
            .map(|i| format!("BEGIN:VEVENT\nUID:{i}\nDTSTART:20260101T100000Z\nRRULE:FREQ=DAILY\nEND:VEVENT\n"))
            .collect();
        let many = read(&many);
        assert_eq!((many.events.len(), many.skipped.len()), (read::MAX_EVENTS, 1));
        let broken = read(&"BEGIN:VEVENT\nSUMMARY:A\nEND:VEVENT\n".repeat(1000).replace("A\n", "B\n"));
        assert_eq!((broken.events.len(), broken.skipped.len()), (0, 1));
        assert!(begin.elapsed() < Duration::from_secs(10), "{:?}", begin.elapsed());
    }

    #[test]
    fn a_hostile_file_costs_little() {
        let begin = Instant::now();
        // The same event over and over, each time in another zone that nobody knows.
        let alike: String = (0..20_000)
            .map(|i| format!("BEGIN:VEVENT\nUID:1\nSUMMARY:{i}\nDTSTART;TZID=z{i}:20260101T100000\nEND:VEVENT\n"))
            .collect();
        assert_eq!(read(&alike).events.len(), 20_000);
        // A long text that is copied for every single date.
        let date = |i: i64| crate::time::add_days(date(2026, 1, 1), i).strftime("%Y%m%d").to_string();
        let dates: Vec<String> = (0..5_000).map(date).collect();
        let copies = read(&vevent(&format!(
            "DTSTART;VALUE=DATE:20260101\nDESCRIPTION:{}\nRDATE:{}",
            "x".repeat(100_000),
            dates.join(",")
        )));
        assert!(copies.events.len() < 500 && copies.skipped[0].contains("too many events"), "{:?}", copies.skipped);
        let long = format!("BEGIN:VALARM\nTRIGGER:-P{}\nEND:VALARM", "999999999W".repeat(20_000));
        let zone = "a/".repeat(500_000);
        for (body, note) in [
            (format!("DTSTART:20260101T100000Z\n{long}"), "A reminder of “Lunch” could not be taken over."),
            (format!("DTSTART;TZID={zone}:20260101T100000"), "is not known"),
        ] {
            let read = read(&vevent(&body));
            assert!(read.skipped[0].contains(note) && read.skipped[0].len() < 300);
        }
        let endless = "DTSTART:20260131T100000Z\nRRULE:FREQ=MONTHLY;COUNT=4000000000\n";
        let endless: String =
            (0..2_000).map(|i| vevent(&format!("{endless}X:{i}")).replace("UID:1\n", "") + "\n").collect();
        let endless = read(&endless);
        for event in &endless.events {
            assert_eq!(keys(event, "2150-01-01", "2150-02-01"), ["2150-01-31"]);
        }
        assert_eq!(endless.events.len(), 2_000);
        assert!(import(&"BEGIN:VCALENDAR\n".repeat(3)).is_ok());
        assert!(import(&"A:\n".repeat(read::MAX_LINES + 1)).unwrap_err().contains("too many lines"));
        assert!(begin.elapsed() < Duration::from_secs(20), "{:?}", begin.elapsed());
    }

    #[test]
    fn the_newest_version_of_an_event_wins() {
        let version = |sequence: u32, day: u32| vevent(&format!("SEQUENCE:{sequence}\nDTSTART:202601{day:02}T100000Z"));
        let read_both = read(&format!("{}\n{}", version(2, 12), version(1, 11)));
        assert_eq!(read_both.events.len(), 1);
        assert_eq!(read_both.events[0].when.first_date(), day("2026-01-12"));
        assert_eq!(read(&format!("{}\n{}", version(1, 12), version(1, 11))).events.len(), 2);
        assert_eq!(read(&format!("{0}\n{0}", version(1, 12))).events.len(), 1);
    }

    #[test]
    fn half_files_never_panic() {
        let text = export(&samples());
        let bytes = text.as_bytes();
        for end in (0..bytes.len()).step_by(17) {
            let _ = import_bytes(&bytes[..end], &TimeZone::UTC);
        }
        let mut seed = 1u32;
        for _ in 0..150 {
            let mut broken = bytes.to_vec();
            for _ in 0..20 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let at = (seed >> 8) as usize % broken.len();
                broken[at] = b"\r\n:;=,0T9Z\\\"PMx\xC3"[(seed >> 3) as usize % 16];
            }
            if let Ok(found) = import_bytes(&broken, &TimeZone::UTC) {
                export(&found.events);
            }
        }
    }
}
