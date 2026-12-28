use super::{IcsImport, rule, zones};
use crate::calendar::event::{Change, Event, Reminder, When};
use crate::calendar::recur::{Ends, REMINDER_HOUR, Series, has_appearances};
use crate::projects::Tint;
use crate::time::add_days;
use jiff::SignedDuration;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const MAX_BYTES: usize = 20 << 20;
pub const MAX_EVENTS: usize = 20_000;
const MAX_NOTES: usize = 100;
pub const MAX_LINES: usize = 1_000_000;
const MAX_DEPTH: usize = 8;
const MAX_TITLE: usize = 500;
const MAX_TEXT: usize = 100_000;
const MAX_REMINDERS: usize = 50;
/// Parts that stand side by side in a calendar.
const ENTRIES: [&str; 5] = ["VEVENT", "VTODO", "VJOURNAL", "VFREEBUSY", "VTIMEZONE"];

pub fn calendar(bytes: &[u8], local: &TimeZone) -> Result<IcsImport, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!("This calendar file is larger than {} MB.", MAX_BYTES >> 20));
    }
    let files = parts(bytes)?;
    if !files.iter().any(|part| part.name == "VCALENDAR") {
        return Err("This is not a calendar file.".into());
    }
    let mut out = Found::default();
    for file in files.iter().filter(|part| part.name == "VCALENDAR") {
        let home = file.get("X-WR-TIMEZONE").and_then(|line| zones::find(line.value.trim()));
        let floating = home.clone().unwrap_or_else(|| crate::time::zone_name(local));
        let mut defined = HashMap::new();
        for zone in file.parts.iter().filter(|part| part.name == "VTIMEZONE") {
            defined.entry(zone.text("TZID").trim().to_string()).or_insert(zone);
        }
        Reader { file, home, floating, defined, zones: HashMap::new(), out: &mut out }.read();
    }
    Ok(out.finish())
}

struct Line {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Line {
    fn parse(text: &str) -> Option<Self> {
        let (name, mut rest) = text.split_at(text.find([':', ';'])?);
        let mut params = Vec::new();
        while let Some(more) = rest.strip_prefix(';') {
            let (key, value) = more.split_once('=')?;
            let mut quoted = false;
            let end = value.find(|c| {
                quoted ^= c == '"';
                !quoted && matches!(c, ';' | ':')
            })?;
            let key = key.to_ascii_uppercase();
            if matches!(key.as_str(), "TZID" | "VALUE" | "RELATED" | "RANGE") {
                params.push((key, value[..end].replace('"', "")));
            }
            rest = &value[end..];
        }
        let value = rest.strip_prefix(':')?.to_string();
        Some(Self { name: name.trim().to_ascii_uppercase(), params, value })
    }

    fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }
}

/// What stands between a `BEGIN` and its `END`.
struct Part {
    name: String,
    lines: Vec<Line>,
    parts: Vec<Part>,
    complete: bool,
}

impl Part {
    fn new(name: String) -> Self {
        Self { name, lines: Vec::new(), parts: Vec::new(), complete: false }
    }

    fn all(&self, name: &str) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(move |line| line.name == name)
    }

    fn get(&self, name: &str) -> Option<&Line> {
        self.all(name).next()
    }

    fn text(&self, name: &str) -> String {
        self.get(name).map(|line| unescape(&line.value)).unwrap_or_default()
    }
}

/// Joins folded lines before the text is decoded, because some programs fold in
/// the middle of a letter.
fn unfold(bytes: &[u8]) -> impl Iterator<Item = Vec<u8>> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let lines = bytes.split(|b| *b == b'\n').map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    let mut lines = lines.peekable();
    std::iter::from_fn(move || {
        let mut line = lines.next()?.to_vec();
        while let Some([_, rest @ ..]) = lines.next_if(|next| matches!(next, [b' ' | b'\t', ..])) {
            line.extend_from_slice(rest);
        }
        Some(line)
    })
}

fn parts(bytes: &[u8]) -> Result<Vec<Part>, String> {
    let mut open = vec![Part::new(String::new())];
    let lines = unfold(bytes).filter_map(|line| Line::parse(&String::from_utf8_lossy(&line)));
    for (count, line) in lines.enumerate() {
        if count >= MAX_LINES {
            return Err("This calendar file has too many lines.".into());
        }
        if !matches!(line.name.as_str(), "BEGIN" | "END") {
            if let Some(part) = open.last_mut() {
                part.lines.push(line);
            }
            continue;
        }
        let name = line.value.trim().to_ascii_uppercase();
        let depth = open.iter().skip(1).position(|part| part.name == name).map(|at| at + 1);
        if line.name == "END" {
            if let Some(depth) = depth {
                open[depth].complete = true;
                close(&mut open, depth);
            }
            continue;
        }
        // A calendar or an entry never stands inside another one, so what is
        // still open was cut off.
        if name == "VCALENDAR" {
            close(&mut open, 1);
        } else if ENTRIES.contains(&name.as_str()) && open.len() > 1 {
            close(&mut open, 2);
        }
        if open.len() > MAX_DEPTH {
            return Err("This calendar file is damaged.".into());
        }
        open.push(Part::new(name));
    }
    close(&mut open, 1);
    Ok(open.pop().map(|root| root.parts).unwrap_or_default())
}

/// Puts the parts from `depth` on into the ones that hold them.
fn close(open: &mut Vec<Part>, depth: usize) {
    while open.len() > depth.max(1) {
        if let (Some(part), Some(parent)) = (open.pop(), open.last_mut()) {
            parent.parts.push(part);
        }
    }
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => {}
            },
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

/// A date such as `20260328`.
pub fn day(text: &str) -> Option<Date> {
    if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Date::new(text[..4].parse().ok()?, text[4..6].parse().ok()?, text[6..].parse().ok()?).ok()
}

/// A date and time such as `20260328T090000`, and whether a `Z` for UTC follows.
pub fn clock(text: &str) -> Option<(DateTime, bool)> {
    let (date, time) = text.split_once(['T', 't'])?;
    let (time, utc) = time.strip_suffix(['Z', 'z']).map_or((time, false), |time| (time, true));
    if time.len() != 6 || !time.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part = |at: usize| time[at..at + 2].parse::<i8>().ok();
    // A leap second counts as the second before it.
    let time = Time::new(part(0)?, part(2)?, part(4)?.min(59), 0).ok()?;
    Some((DateTime::from_parts(day(date)?, time), utc))
}

/// A length such as `-PT15M` or `P1DT12H`. Days can be longer or shorter than
/// 24 hours, so they are kept apart.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Length {
    days: i64,
    seconds: i64,
}

fn length(text: &str) -> Option<Length> {
    let text = Some(text.trim()).filter(|text| text.len() < 100)?;
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let mut out = Length { days: 0, seconds: 0 };
    let (mut digits, mut any) = (String::new(), false);
    for c in rest.strip_prefix('P')?.chars() {
        if c.is_ascii_digit() && digits.len() < 9 {
            digits.push(c);
            continue;
        }
        if c == 'T' && digits.is_empty() {
            continue;
        }
        let count: i64 = std::mem::take(&mut digits).parse().ok()?;
        match c {
            'W' => out.days += count * 7,
            'D' => out.days += count,
            'H' => out.seconds += count * 3600,
            'M' => out.seconds += count * 60,
            'S' => out.seconds += count,
            _ => return None,
        }
        any = true;
    }
    (any && digits.is_empty()).then_some(Length { days: out.days * sign, seconds: out.seconds * sign })
}

#[derive(Clone, Debug)]
enum Moment {
    Day(Date),
    Time(DateTime, String),
}

impl Moment {
    /// The date on the clocks of `zone`, which names an appearance of a series
    /// there.
    fn date(&self, zone: Option<&str>) -> Date {
        match (self, zone) {
            (Moment::Time(at, from), Some(zone)) => convert(*at, from, zone).map_or(*at, |(at, _)| at).date(),
            (Moment::Time(at, _), None) => at.date(),
            (Moment::Day(date), _) => *date,
        }
    }

    /// The same event at this moment, or on `date` when one of them is a day.
    fn place(&self, when: &When, date: Date) -> Option<When> {
        match (self, when) {
            (Moment::Time(at, zone), When::Time { start, end, .. }) => {
                let end = at.checked_add(start.duration_until(*end)).ok()?;
                Some(When::Time { start: *at, end, zone: zone.clone() })
            }
            _ => when.moved(when.first_date().duration_until(date).as_hours() / 24),
        }
    }
}

/// The same moment on the clocks of another zone, and whether they mean it: in
/// an hour that comes twice they mean the first one.
fn convert(at: DateTime, from: &str, to: &str) -> Option<(DateTime, bool)> {
    if from == to {
        return Some((at, true));
    }
    let (from, to) = (TimeZone::get(from).ok()?, TimeZone::get(to).ok()?);
    let moment = from.to_timestamp(at).ok()?;
    let there = to.to_datetime(moment);
    Some((there, to.to_timestamp(there).ok()? == moment))
}

/// An event in UTC on the clocks of `zone`, as people think of it.
fn at_home(when: When, zone: &str) -> When {
    match &when {
        When::Time { start, end, zone: from } if from == "UTC" && zone != "UTC" => {
            let there = |at: &DateTime| convert(*at, from, zone).filter(|(_, exact)| *exact).map(|(at, _)| at);
            match (there(start), there(end)) {
                (Some(start), Some(end)) if start <= end => When::Time { start, end, zone: zone.into() },
                _ => when,
            }
        }
        _ => when,
    }
}

/// The events and remarks of a file, within limits.
#[derive(Default)]
struct Found {
    events: Vec<Event>,
    /// The bytes of text in `events`. One event with many dates in the file is
    /// many events here, each with the whole text.
    text: usize,
    notes: Vec<String>,
    more_notes: usize,
    more_events: usize,
}

impl Found {
    /// Counts one more event and says whether to take it.
    fn has_room(&mut self, event: &Event) -> bool {
        let text = event.title.len() + event.description.len() + event.location.len();
        let room = self.events.len() < MAX_EVENTS && self.text + text <= 2 * MAX_BYTES;
        if room {
            self.text += text
        } else {
            self.more_events += 1
        }
        room
    }

    fn note(&mut self, text: &str) {
        let mut letters = text.chars();
        let text: String = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
        if self.notes.contains(&text) {
            return;
        }
        if self.notes.len() < MAX_NOTES { self.notes.push(text) } else { self.more_notes += 1 }
    }

    fn finish(mut self) -> IcsImport {
        if self.more_notes > 0 {
            self.notes.push(format!("There were {} more remarks like these.", self.more_notes));
        }
        if self.more_events > 0 {
            self.notes.push(format!(
                "The file has too many events. {} were added and {} were left out.",
                self.events.len(),
                self.more_events
            ));
        }
        IcsImport { events: self.events, skipped: self.notes }
    }
}

/// An event of the file before its dates and changes are put together.
struct Draft {
    event: Event,
    /// The zone of its start, if that is a time.
    zone: Option<String>,
    uid: Option<String>,
    sequence: i64,
    cancelled: bool,
    rules: Vec<String>,
    excluded: Vec<Moment>,
    extra: Vec<Moment>,
    /// The appearance that this one replaces.
    replaces: Option<Moment>,
}

/// Events with the same id in the file: the series and its changed dates.
#[derive(Default)]
struct Group {
    series: Vec<Draft>,
    changes: Vec<Draft>,
}

struct Reader<'a> {
    file: &'a Part,
    /// The zone the file says it belongs to.
    home: Option<String>,
    /// The zone for times that do not name one.
    floating: String,
    /// The definitions of zones in the file.
    defined: HashMap<String, &'a Part>,
    zones: HashMap<String, String>,
    out: &'a mut Found,
}

fn quoted(title: &str) -> String {
    if title.is_empty() { "an event without a title".into() } else { format!("“{title}”") }
}

impl Reader<'_> {
    fn read(mut self) {
        let file = self.file;
        let mut groups: Vec<Group> = Vec::new();
        let mut known: HashMap<String, usize> = HashMap::new();
        let (mut others, mut more) = (0, 0);
        for part in &file.parts {
            match part.name.as_str() {
                "VEVENT" => {}
                "VTODO" | "VJOURNAL" => {
                    others += 1;
                    continue;
                }
                _ => continue,
            }
            let draft = match self.draft(part) {
                Ok(draft) => draft,
                Err(reason) => {
                    let title = title(part);
                    self.out.note(&format!("{} was left out because {reason}.", quoted(&title)));
                    continue;
                }
            };
            more += usize::from(["ATTENDEE", "ATTACH", "CATEGORIES"].iter().any(|name| part.get(name).is_some()));
            let at = match &draft.uid {
                Some(uid) => *known.entry(uid.clone()).or_insert(groups.len()),
                None => groups.len(),
            };
            if at == groups.len() {
                groups.push(Group::default());
            }
            let group = &mut groups[at];
            if draft.replaces.is_some() { group.changes.push(draft) } else { group.series.push(draft) }
        }
        for group in groups {
            self.group(group);
        }
        if others > 0 {
            self.out.note(&format!("To-dos and journal entries are not events. Left out: {others}."));
        }
        if more > 0 {
            self.out.note(&format!("Guests, attachments and categories are not kept. Events that had some: {more}."));
        }
    }

    fn draft(&mut self, part: &Part) -> Result<Draft, &'static str> {
        if !part.complete {
            return Err("the file ends or breaks off in the middle of it");
        }
        let (when, zone) = self.when(part)?;
        let mut event = Event::new(title(part), when);
        event.description = part.text("DESCRIPTION");
        event.location = part.text("LOCATION");
        let link = part.get("URL").map(|line| line.value.trim()).filter(|link| !link.is_empty());
        if let Some(link) = link.filter(|link| !event.description.contains(link)) {
            let gap = if event.description.is_empty() { "" } else { "\n\n" };
            event.description.push_str(&format!("{gap}{link}"));
        }
        for text in [&mut event.description, &mut event.location] {
            if let Some((end, _)) = text.char_indices().nth(MAX_TEXT) {
                text.truncate(end);
                self.out.note(&format!("A text of {} was too long and was cut.", quoted(&event.title)));
            }
        }
        let color = part.text("COLOR").trim().to_lowercase();
        event.color = Tint::ALL.into_iter().find(|t| t.label().to_lowercase() == color).unwrap_or_default();
        let stamp = |name| TimeZone::UTC.to_timestamp(clock(part.get(name)?.value.trim())?.0).ok();
        event.created = stamp("CREATED").unwrap_or(event.created);
        event.updated = stamp("LAST-MODIFIED").unwrap_or(event.created);
        let repeats = part.lines.iter().any(|line| matches!(line.name.as_str(), "RRULE" | "RDATE" | "RECURRENCE-ID"));
        for alarm in part.parts.iter().filter(|p| p.name == "VALARM") {
            match self.reminder(alarm, &event.when, repeats) {
                Some(Ok(reminder)) => event.reminders.push(reminder),
                Some(Err(())) => {
                    self.out.note(&format!("A reminder of {} could not be taken over.", quoted(&event.title)));
                }
                None => {}
            }
        }
        event.reminders.sort_unstable();
        event.reminders.dedup();
        if event.reminders.len() > MAX_REMINDERS {
            event.reminders.truncate(MAX_REMINDERS);
            self.out.note(&format!("{} has too many reminders. {MAX_REMINDERS} were kept.", quoted(&event.title)));
        }
        let replaces = match part.get("RECURRENCE-ID") {
            Some(line) => {
                let moment = self.moment(line, &line.value, zone.as_deref());
                Some(moment.ok_or("it changes a date that cannot be read")?)
            }
            None => None,
        };
        if part.get("RECURRENCE-ID").is_some_and(|line| line.param("RANGE").is_some()) {
            self.out.note(&format!(
                "{} was changed from one date on. Only that date was changed here.",
                quoted(&event.title)
            ));
        }
        let mut rules: Vec<String> = part.all("RRULE").map(|line| line.value.trim().to_string()).collect();
        rules.dedup();
        // A rule for dates to leave out cannot be kept, so the whole rule is not.
        rules.extend(part.all("EXRULE").map(|_| String::new()));
        Ok(Draft {
            uid: part.get("UID").map(|line| line.value.trim().to_string()).filter(|uid| !uid.is_empty()),
            sequence: part.get("SEQUENCE").and_then(|line| line.value.trim().parse().ok()).unwrap_or(0),
            cancelled: part.text("STATUS").trim().eq_ignore_ascii_case("CANCELLED"),
            rules,
            excluded: self.moments(part, "EXDATE", &event.title, zone.as_deref()),
            extra: self.moments(part, "RDATE", &event.title, zone.as_deref()),
            replaces,
            event,
            zone,
        })
    }

    /// When an event is, and the zone of its start if that is a time.
    fn when(&mut self, part: &Part) -> Result<(When, Option<String>), &'static str> {
        let line = part.get("DTSTART").ok_or("it has no start")?;
        let start = self.moment(line, &line.value, None).ok_or("its start cannot be read")?;
        let zone = if let Moment::Time(_, zone) = &start { Some(zone.clone()) } else { None };
        let end = match part.get("DTEND") {
            Some(line) => Some(self.moment(line, &line.value, zone.as_deref()).ok_or("its end cannot be read")?),
            None => None,
        };
        let long = match part.get("DURATION") {
            Some(line) => Some(length(&line.value).ok_or("its length cannot be read")?),
            None => None,
        };
        let when = match (start, end) {
            (Moment::Day(first), Some(Moment::Day(end))) if end < first => return Err("it ends before it starts"),
            // The end is the day after the last one. Some programs repeat the start.
            (Moment::Day(first), Some(Moment::Day(end))) => When::Day { first, last: add_days(end, -1).max(first) },
            (Moment::Day(first), None) => {
                let days =
                    long.map_or(1, |l| l.days + l.seconds.div_euclid(86_400) + i64::from(l.seconds % 86_400 != 0));
                let last = When::Day { first, last: first }.moved(days.max(1) - 1).ok_or("it is too long")?.last_date();
                When::Day { first, last }
            }
            (Moment::Time(start, zone), end) => {
                let end = match end {
                    Some(Moment::Time(end, there)) => {
                        ending(start, end, &there, &zone).ok_or("its end cannot be read")?
                    }
                    Some(Moment::Day(_)) => return Err("its start and its end do not fit together"),
                    None => {
                        let once = part.get("RRULE").is_none();
                        long.map_or(Some(start), |long| later(start, long, &zone, once)).ok_or("it is too long")?
                    }
                };
                match end {
                    end if end < start => return Err("it ends before it starts"),
                    end if whole_days(part, start, end) => {
                        When::Day { first: start.date(), last: add_days(end.date(), -1) }
                    }
                    end => When::Time { start, end, zone },
                }
            }
            (Moment::Day(_), Some(Moment::Time(..))) => return Err("its start and its end do not fit together"),
        };
        Ok((when, zone))
    }

    /// Reads a date or a time. One that does not name a zone is in `zone`, or
    /// else in the one for the whole file.
    fn moment(&mut self, line: &Line, value: &str, zone: Option<&str>) -> Option<Moment> {
        let value = value.trim();
        if let Some(date) = day(value) {
            return Some(Moment::Day(date));
        }
        let (at, utc) = clock(value)?;
        if line.param("VALUE") == Some("DATE") {
            return Some(Moment::Day(at.date()));
        }
        let zone = match line.param("TZID") {
            _ if utc => "UTC".into(),
            Some(name) => self.zone(name),
            None => zone.unwrap_or(&self.floating).into(),
        };
        Some(Moment::Time(at, zone))
    }

    fn moments(&mut self, part: &Part, name: &str, title: &str, zone: Option<&str>) -> Vec<Moment> {
        let mut out = Vec::new();
        let mut unread = false;
        for line in part.all(name) {
            for value in line.value.split(',').filter(|v| !v.trim().is_empty()) {
                match self.moment(line, value, zone) {
                    Some(moment) => out.push(moment),
                    None => unread = true,
                }
            }
        }
        if unread {
            self.out.note(&format!("Not all dates of {} could be read.", quoted(title)));
        }
        out
    }

    fn zone(&mut self, name: &str) -> String {
        if let Some(found) = self.zones.get(name) {
            return found.clone();
        }
        let zone = zones::find(name.trim()).or_else(|| self.defined_zone(name)).unwrap_or_else(|| {
            let short: String = name.chars().take(100).collect();
            self.out.note(&format!(
                "The time zone “{short}” is not known. Its times were read as times in {}.",
                self.floating
            ));
            self.floating.clone()
        });
        self.zones.insert(name.into(), zone.clone());
        zone
    }

    /// What the file itself says about a zone with an unknown name.
    fn defined_zone(&self, name: &str) -> Option<String> {
        let zone = self.defined.get(name.trim())?;
        if let Some(found) = zone.get("X-LIC-LOCATION").and_then(|line| zones::find(line.value.trim())) {
            return Some(found);
        }
        let mut offsets: Vec<i32> =
            zone.parts.iter().map(|part| offset(part.get("TZOFFSETTO")?.value.trim())).collect::<Option<_>>()?;
        offsets.dedup();
        match offsets.as_slice() {
            [always] => zones::fixed(*always),
            _ => None,
        }
    }

    /// `None` when there is nothing to remind of.
    fn reminder(&mut self, alarm: &Part, when: &When, repeats: bool) -> Option<Result<Reminder, ()>> {
        if alarm.text("ACTION").trim().eq_ignore_ascii_case("NONE") {
            return None;
        }
        let trigger = alarm.get("TRIGGER")?;
        Some(self.minutes_before(trigger, when, repeats).map(Reminder).ok_or(()))
    }

    fn minutes_before(&mut self, trigger: &Line, when: &When, repeats: bool) -> Option<u32> {
        let (start, end) = when.span(&TimeZone::UTC)?;
        let mut from_start = match length(&trigger.value) {
            Some(length) => length.days * 86_400 + length.seconds,
            None if repeats => return None,
            None => {
                let Moment::Time(at, zone) = self.moment(trigger, &trigger.value, None)? else { return None };
                let at = TimeZone::get(&zone).ok()?.to_timestamp(at).ok()?;
                start.timestamp().duration_until(at).as_secs()
            }
        };
        if trigger.param("RELATED").is_some_and(|to| to.eq_ignore_ascii_case("END")) {
            from_start += start.duration_until(&end).as_secs();
        }
        let base = if when.is_all_day() { i64::from(REMINDER_HOUR) * 3600 } else { 0 };
        let before = base - from_start;
        if before < 0 { None } else { u32::try_from(before.div_euclid(60) + i64::from(before % 60 != 0)).ok() }
    }

    fn group(&mut self, mut group: Group) {
        let newest = group.series.iter().map(|d| d.sequence).max().unwrap_or(0);
        let mut seen = HashSet::new();
        group.series.retain(|d| d.sequence == newest && seen.insert((d.event.when.clone(), d.event.title.clone())));
        group.changes.sort_by_key(|d| d.sequence);
        // Without the series, a changed date is an event of its own.
        let Some(last) = group.series.pop() else {
            group.changes.into_iter().filter(|d| !d.cancelled).for_each(|d| self.add(d.event));
            return;
        };
        for draft in group.series {
            self.series(draft, Vec::new());
        }
        self.series(last, group.changes);
    }

    fn add(&mut self, event: Event) {
        if self.out.has_room(&event) {
            self.take(event);
        }
    }

    fn take(&mut self, mut event: Event) {
        if let (None, Some(home)) = (&event.repeats, &self.home) {
            event.when = at_home(event.when, home);
        }
        self.out.events.push(event);
    }

    fn series(&mut self, draft: Draft, changes: Vec<Draft>) {
        let mut event = draft.event;
        if draft.cancelled {
            self.out.note(&format!("{} was cancelled and was left out.", quoted(&event.title)));
            return;
        }
        let zone = draft.zone.as_deref();
        let alone = event.clone();
        event.repeats = match (draft.rules.as_slice(), &event.when) {
            ([text], When::Time { start, .. }) => rule::read(text, *start, zone),
            ([text], When::Day { first, .. }) => rule::read(text, first.to_datetime(Time::midnight()), zone),
            _ => None,
        };
        if event.repeats.is_none() && !draft.rules.is_empty() {
            self.out.note(&format!(
                "{} repeats in a way that is not supported here. Only its first date was added.",
                quoted(&event.title)
            ));
        }
        // Dates that the rule does not give, each as an event of its own.
        let mut single: BTreeMap<Date, When> = BTreeMap::new();
        let first = event.when.first_date();
        if event.repeats.is_none() || !Series::of(&event).contains(first) {
            single.insert(first, event.when.clone());
            count_one_less(&mut event);
        }
        let series = Series::of(&event);
        let given = |event: &Event, key: Date| event.repeats.is_some() && series.contains(key);
        for moment in &draft.extra {
            let key = moment.date(zone);
            if let Some(when) = moment.place(&event.when, key).filter(|_| !given(&event, key)) {
                single.entry(key).or_insert(when);
            }
        }
        let excluded: BTreeSet<Date> = draft.excluded.iter().map(|moment| moment.date(zone)).collect();
        for key in &excluded {
            single.remove(key);
            if given(&event, *key) {
                event.changes.insert(*key, Change::Skip);
            }
        }
        let mut replaced = Vec::new();
        for change in changes {
            let Some(key) = change.replaces.as_ref().map(|moment| moment.date(zone)) else { continue };
            // The series was edited later and does without this date.
            if change.sequence < draft.sequence && excluded.contains(&key) {
                continue;
            }
            single.remove(&key);
            match (given(&event, key), change.cancelled) {
                (true, true) => drop(event.changes.insert(key, Change::Skip)),
                (true, false) => apply(&mut event, key, change.event),
                (false, true) => {}
                (false, false) => replaced.push(change.event),
            }
        }
        for when in single.into_values() {
            if self.out.has_room(&alone) {
                self.take(Event { id: crate::Id::new("e"), when, ..alone.clone() });
            }
        }
        if event.repeats.is_some() && has_appearances(&event) {
            self.add(event);
        }
        replaced.into_iter().for_each(|event| self.add(event));
    }
}

fn title(part: &Part) -> String {
    let title = part.text("SUMMARY").split_whitespace().collect::<Vec<_>>().join(" ");
    title.chars().take(MAX_TITLE).collect()
}

/// The start of an event counts as one of its appearances, also when the rule
/// does not give that date.
fn count_one_less(event: &mut Event) {
    if let Some(Ends::After { count }) = event.repeats.as_mut().map(|rule| &mut rule.ends) {
        *count -= 1;
        if *count == 0 {
            event.repeats = None;
        }
    }
}

fn apply(event: &mut Event, key: Date, change: Event) {
    let when = match &event.when {
        When::Time { zone, .. } => at_home(change.when, zone),
        When::Day { .. } => change.when,
    };
    let own = |theirs: String, ours: &String| (theirs != *ours).then_some(theirs);
    let title = own(change.title, &event.title);
    let description = own(change.description, &event.description);
    let location = own(change.location, &event.location);
    event.set_change(key, when, title, description, location);
}

/// An end from another zone on the clocks of the start. In the second of two
/// equal hours it can read as before the start, then the length counts.
fn ending(start: DateTime, end: DateTime, from: &str, zone: &str) -> Option<DateTime> {
    let (at, exact) = convert(end, from, zone)?;
    if exact || at >= start {
        return Some(at);
    }
    let begin = TimeZone::get(zone).ok()?.to_timestamp(start).ok()?;
    let end = TimeZone::get(from).ok()?.to_timestamp(end).ok()?;
    start.checked_add(begin.duration_until(end)).ok()
}

/// The end of something that starts at `start`: whole days on the calendar, the
/// rest as time that passes. An event that repeats is there on other days too,
/// so a clock change on the first one does not count. It cannot count either
/// when the end is in the second of two equal hours.
fn later(start: DateTime, long: Length, zone: &str, once: bool) -> Option<DateTime> {
    let day = When::Time { start, end: start, zone: zone.into() }.moved(long.days)?;
    let When::Time { start, .. } = day else { return None };
    let rest = SignedDuration::from_secs(long.seconds);
    let zone = TimeZone::get(zone).ok()?;
    let end = zone.to_timestamp(start).ok()?.checked_add(rest).ok()?;
    let there = zone.to_datetime(end);
    if once && zone.to_timestamp(there).ok()? == end { Some(there) } else { start.checked_add(rest).ok() }
}

/// Outlook can write an all-day event from midnight to midnight, with a mark.
fn whole_days(part: &Part, start: DateTime, end: DateTime) -> bool {
    let marked = part.text("X-MICROSOFT-CDO-ALLDAYEVENT").trim().eq_ignore_ascii_case("TRUE");
    marked && start < end && [start, end].iter().all(|at| at.time() == Time::midnight())
}

/// Seconds ahead of UTC for text such as `-0530`.
fn offset(text: &str) -> Option<i32> {
    let digits = text.strip_prefix(['+', '-'])?;
    if !matches!(digits.len(), 4 | 6) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part = |at: usize| digits.get(at..at + 2).map_or(Some(0), |t| t.parse::<i32>().ok());
    let seconds = part(0)? * 3600 + part(2)? * 60 + part(4)?;
    Some(if text.starts_with('-') { -seconds } else { seconds })
}
