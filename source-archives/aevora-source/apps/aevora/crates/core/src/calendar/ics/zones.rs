//! Time zones in calendar files: finding the zone behind a name, and writing
//! the definition that a file has to carry for each zone it uses.

use super::write::{Out, clock};
use jiff::civil::{Date, DateTime, Weekday, date};
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp};

/// The IANA name for a zone name in a file. Outlook uses the names of Windows,
/// and some programs put a path of their own in front of the IANA name.
pub fn find(name: &str) -> Option<String> {
    let name = Some(name).filter(|name| name.len() < 200)?;
    let known = |name: &str| TimeZone::get(name).ok()?.iana_name().map(String::from);
    let windows = || WINDOWS.iter().find(|(windows, _)| windows.eq_ignore_ascii_case(name));
    let parts = || name.match_indices('/').filter_map(|(at, _)| known(name.get(at + 1..)?));
    known(name).or_else(|| known(windows()?.1)).or_else(|| parts().next())
}

/// The zone that is always this many seconds ahead of UTC, for whole hours.
pub fn fixed(seconds: i32) -> Option<String> {
    match seconds / 3600 {
        _ if seconds % 3600 != 0 => None,
        0 => Some("UTC".into()),
        // These names count the other way round.
        hours => find(&format!("Etc/GMT{:+}", -hours)),
    }
}

/// One change of the clocks.
struct Turn {
    at: Timestamp,
    from: Offset,
    to: Offset,
    name: String,
    summer: bool,
    /// What the clocks show at that moment, before the change.
    clock: DateTime,
}

impl Turn {
    fn at(zone: &TimeZone, at: Timestamp) -> Option<Self> {
        let earlier = at.checked_sub(SignedDuration::from_secs(1)).ok()?;
        let (before, after) = (zone.to_offset_info(earlier), zone.to_offset_info(at));
        let (from, to) = (before.offset(), after.offset());
        (from != to).then(|| Self {
            at,
            from,
            to,
            name: after.abbreviation().into(),
            // Ireland calls its winter time the exception, so ask both sides.
            summer: to > from && (before.dst().is_dst() || after.dst().is_dst()),
            clock: from.to_datetime(at),
        })
    }

    fn is_like(&self, other: &Self) -> bool {
        (self.from, self.to, self.summer) == (other.from, other.to, other.summer) && self.name == other.name
    }

    /// True for the change a year after the last of `run`, on the same weekday
    /// and within the same seven days of the month.
    fn continues(&self, run: &[Turn]) -> bool {
        let Some(last) = run.last() else { return false };
        let shape = |t: &Turn| (t.clock.month(), t.clock.weekday(), t.clock.time());
        let days = || run.iter().chain([self]).map(|t| t.clock.day());
        self.is_like(last)
            && shape(self) == shape(last)
            && last.clock.year() + 1 == self.clock.year()
            && days().max().unwrap_or(0) - days().min().unwrap_or(0) < 7
    }

    fn write(&self, out: &mut Out, more: &str) {
        let kind = if self.summer { "DAYLIGHT" } else { "STANDARD" };
        out.line(&format!("BEGIN:{kind}"));
        out.line(&format!("DTSTART:{}", clock(self.clock)));
        out.line(&format!("TZOFFSETFROM:{}", offset(self.from)));
        out.line(&format!("TZOFFSETTO:{}", offset(self.to)));
        out.line(&format!("TZNAME:{}", self.name));
        out.line(more);
        out.line(&format!("END:{kind}"));
    }
}

fn offset(offset: Offset) -> String {
    let (sign, seconds) = (if offset.seconds() < 0 { '-' } else { '+' }, offset.seconds().abs());
    let text = format!("{sign}{:02}{:02}", seconds / 3600, seconds / 60 % 60);
    if seconds % 60 == 0 { text } else { format!("{text}{:02}", seconds % 60) }
}

pub fn weekday(day: Weekday) -> &'static str {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"][day.to_monday_zero_offset() as usize]
}

/// Such as `RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU`, when the changes repeat.
fn yearly_rule(run: &[Turn]) -> Option<String> {
    let first = run.first().filter(|_| run.len() > 2)?.clock.date();
    let dates = || run.iter().map(|t| t.clock.date());
    let nth = |date: Date| (date.day() - 1) / 7 + 1;
    let day = weekday(first.weekday());
    let which = if dates().all(|d| d.day() + 7 > d.days_in_month()) {
        format!("BYDAY=-1{day}")
    } else if dates().all(|d| nth(d) == nth(first)) {
        format!("BYDAY={}{day}", nth(first))
    } else {
        let (low, high) = (dates().map(Date::day).min()?, dates().map(Date::day).max()?);
        let days: Vec<String> = (low..=high).map(|d| d.to_string()).collect();
        format!("BYDAY={day};BYMONTHDAY={}", days.join(","))
    };
    Some(format!("RRULE:FREQ=YEARLY;BYMONTH={};{which}", first.month()))
}

/// Writes the definition of a zone for all times from `start` on. Changes that
/// come back every year become a rule, because some calendars read nothing
/// else. Changes without a pattern, such as those around Ramadan in Morocco,
/// are listed for as long as they are known.
pub fn write(out: &mut Out, name: &str, zone: &TimeZone, start: Timestamp) {
    let last_year = zone.to_datetime(start).year().saturating_add(30).clamp(2100, 9998);
    let end = zone.to_timestamp(date(last_year + 1, 1, 1).into()).unwrap_or(Timestamp::MAX);
    let next = start.checked_add(SignedDuration::from_secs(1)).unwrap_or(start);
    let in_force = zone.preceding(next).find_map(|t| Turn::at(zone, t.timestamp()));

    out.line("BEGIN:VTIMEZONE");
    out.line(&format!("TZID:{name}"));
    if in_force.is_none() {
        let info = zone.to_offset_info(start);
        let clock = date(zone.to_datetime(start).year().min(1970), 1, 1).into();
        let (from, to, name) = (info.offset(), info.offset(), info.abbreviation().into());
        Turn { at: start, from, to, name, summer: false, clock }.write(out, "");
    }
    let mut runs: Vec<Vec<Turn>> = Vec::new();
    let later = zone.following(start).map(|t| t.timestamp()).take_while(|at| *at < end);
    for turn in in_force.into_iter().chain(later.filter_map(|at| Turn::at(zone, at))) {
        match runs.iter_mut().find(|run| turn.continues(run)) {
            Some(run) => run.push(turn),
            None => runs.push(vec![turn]),
        }
    }
    let mut single: Vec<Vec<Turn>> = Vec::new();
    for run in runs {
        let Some(rule) = yearly_rule(&run) else {
            match single.iter_mut().find(|group| group[0].is_like(&run[0])) {
                Some(group) => group.extend(run),
                None => single.push(run),
            }
            continue;
        };
        let (first, last) = (&run[0], &run[run.len() - 1]);
        let goes_on = last.clock.year() == last_year;
        first.write(
            out,
            &if goes_on { rule } else { format!("{rule};UNTIL={}Z", clock(TimeZone::UTC.to_datetime(last.at))) },
        );
    }
    for group in single {
        let dates: Vec<String> = group[1..].iter().map(|t| clock(t.clock)).collect();
        group[0].write(out, &if dates.is_empty() { String::new() } else { format!("RDATE:{}", dates.join(",")) });
    }
    out.line("END:VTIMEZONE");
}

/// Zone names of Windows, from the Unicode CLDR.
const WINDOWS: [(&str, &str); 142] = [
    ("Afghanistan Standard Time", "Asia/Kabul"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("Alberta Standard Time", "America/Edmonton"),
    ("Aleutian Standard Time", "America/Adak"),
    ("Altai Standard Time", "Asia/Barnaul"),
    ("Arab Standard Time", "Asia/Riyadh"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Arabic Standard Time", "Asia/Baghdad"),
    ("Argentina Standard Time", "America/Argentina/Buenos_Aires"),
    ("Astrakhan Standard Time", "Europe/Astrakhan"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("AUS Central Standard Time", "Australia/Darwin"),
    ("Aus Central W. Standard Time", "Australia/Eucla"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("Azerbaijan Standard Time", "Asia/Baku"),
    ("Azores Standard Time", "Atlantic/Azores"),
    ("Bahia Standard Time", "America/Bahia"),
    ("Bangladesh Standard Time", "Asia/Dhaka"),
    ("Belarus Standard Time", "Europe/Minsk"),
    ("Bougainville Standard Time", "Pacific/Bougainville"),
    ("British Columbia Standard Time", "America/Vancouver"),
    ("Canada Central Standard Time", "America/Regina"),
    ("Cape Verde Standard Time", "Atlantic/Cape_Verde"),
    ("Caucasus Standard Time", "Asia/Yerevan"),
    ("Cen. Australia Standard Time", "Australia/Adelaide"),
    ("Central America Standard Time", "America/Guatemala"),
    ("Central Asia Standard Time", "Asia/Bishkek"),
    ("Central Brazilian Standard Time", "America/Cuiaba"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("Central Pacific Standard Time", "Pacific/Guadalcanal"),
    ("Central Standard Time", "America/Chicago"),
    ("Central Standard Time (Mexico)", "America/Mexico_City"),
    ("Chatham Islands Standard Time", "Pacific/Chatham"),
    ("China Standard Time", "Asia/Shanghai"),
    ("Cuba Standard Time", "America/Havana"),
    ("Dateline Standard Time", "Etc/GMT+12"),
    ("E. Africa Standard Time", "Africa/Nairobi"),
    ("E. Australia Standard Time", "Australia/Brisbane"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("Easter Island Standard Time", "Pacific/Easter"),
    ("Eastern Standard Time", "America/New_York"),
    ("Eastern Standard Time (Mexico)", "America/Cancun"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("Ekaterinburg Standard Time", "Asia/Yekaterinburg"),
    ("Fiji Standard Time", "Pacific/Fiji"),
    ("FLE Standard Time", "Europe/Kyiv"),
    ("Georgian Standard Time", "Asia/Tbilisi"),
    ("GMT Standard Time", "Europe/London"),
    ("Greenland Standard Time", "America/Nuuk"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Haiti Standard Time", "America/Port-au-Prince"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("India Standard Time", "Asia/Kolkata"),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("Jordan Standard Time", "Asia/Amman"),
    ("Kaliningrad Standard Time", "Europe/Kaliningrad"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("Libya Standard Time", "Africa/Tripoli"),
    ("Line Islands Standard Time", "Pacific/Kiritimati"),
    ("Lord Howe Standard Time", "Australia/Lord_Howe"),
    ("Magadan Standard Time", "Asia/Magadan"),
    ("Magallanes Standard Time", "America/Punta_Arenas"),
    ("Manitoba Standard Time", "America/Winnipeg"),
    ("Marquesas Standard Time", "Pacific/Marquesas"),
    ("Mauritius Standard Time", "Indian/Mauritius"),
    ("Middle East Standard Time", "Asia/Beirut"),
    ("Montevideo Standard Time", "America/Montevideo"),
    ("Morocco Standard Time", "Africa/Casablanca"),
    ("Mountain Standard Time", "America/Denver"),
    ("Mountain Standard Time (Mexico)", "America/Mazatlan"),
    ("Myanmar Standard Time", "Asia/Yangon"),
    ("N. Central Asia Standard Time", "Asia/Novosibirsk"),
    ("Namibia Standard Time", "Africa/Windhoek"),
    ("Nepal Standard Time", "Asia/Kathmandu"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("Newfoundland Standard Time", "America/St_Johns"),
    ("Norfolk Standard Time", "Pacific/Norfolk"),
    ("North Asia East Standard Time", "Asia/Irkutsk"),
    ("North Asia Standard Time", "Asia/Krasnoyarsk"),
    ("North Korea Standard Time", "Asia/Pyongyang"),
    ("Omsk Standard Time", "Asia/Omsk"),
    ("Pacific SA Standard Time", "America/Santiago"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("Pacific Standard Time (Mexico)", "America/Tijuana"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("Paraguay Standard Time", "America/Asuncion"),
    ("Qyzylorda Standard Time", "Asia/Qyzylorda"),
    ("Romance Standard Time", "Europe/Paris"),
    ("Russia Time Zone 10", "Asia/Srednekolymsk"),
    ("Russia Time Zone 11", "Asia/Kamchatka"),
    ("Russia Time Zone 3", "Europe/Samara"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("SA Eastern Standard Time", "America/Cayenne"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("SA Western Standard Time", "America/La_Paz"),
    ("Saint Pierre Standard Time", "America/Miquelon"),
    ("Sakhalin Standard Time", "Asia/Sakhalin"),
    ("Samoa Standard Time", "Pacific/Apia"),
    ("Sao Tome Standard Time", "Africa/Sao_Tome"),
    ("Saratov Standard Time", "Europe/Saratov"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("South Sudan Standard Time", "Africa/Juba"),
    ("Sri Lanka Standard Time", "Asia/Colombo"),
    ("Sudan Standard Time", "Africa/Khartoum"),
    ("Syria Standard Time", "Asia/Damascus"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("Tasmania Standard Time", "Australia/Hobart"),
    ("Tocantins Standard Time", "America/Araguaina"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Tomsk Standard Time", "Asia/Tomsk"),
    ("Tonga Standard Time", "Pacific/Tongatapu"),
    ("Transbaikal Standard Time", "Asia/Chita"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Turks And Caicos Standard Time", "America/Grand_Turk"),
    ("Ulaanbaatar Standard Time", "Asia/Ulaanbaatar"),
    ("US Eastern Standard Time", "America/Indiana/Indianapolis"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("UTC", "Etc/UTC"),
    ("UTC+12", "Etc/GMT-12"),
    ("UTC+13", "Etc/GMT-13"),
    ("UTC-02", "Etc/GMT+2"),
    ("UTC-08", "Etc/GMT+8"),
    ("UTC-09", "Etc/GMT+9"),
    ("UTC-11", "Etc/GMT+11"),
    ("Venezuela Standard Time", "America/Caracas"),
    ("Vladivostok Standard Time", "Asia/Vladivostok"),
    ("Volgograd Standard Time", "Europe/Volgograd"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("W. Central Africa Standard Time", "Africa/Lagos"),
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("W. Mongolia Standard Time", "Asia/Hovd"),
    ("West Asia Standard Time", "Asia/Tashkent"),
    ("West Bank Standard Time", "Asia/Hebron"),
    ("West Pacific Standard Time", "Pacific/Port_Moresby"),
    ("Yakutsk Standard Time", "Asia/Yakutsk"),
    ("Yukon Standard Time", "America/Whitehorse"),
];
