use super::event::{Change, Event, Occurrence, Reminder, Scope, When};
use crate::Id;
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "kind")]
pub enum Ends {
    #[default]
    Never,
    /// The last date an appearance may start on.
    On { date: Date },
    /// Counts every appearance, also those that were removed later.
    After { count: u32 },
}

/// A repeat rule. Dates are counted from the event's first date in the event's
/// own zone, and the first appearance is on the first date of the rule on or
/// after it. A rule that gives no date at all leaves the event on its first
/// date, so that it cannot get lost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recurrence {
    pub every: Frequency,
    /// 1 for every week, 2 for every other week.
    pub interval: u32,
    /// Days of the week for a weekly rule. Empty means the first date's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "weekdays")]
    pub weekdays: Vec<Weekday>,
    /// For a monthly rule: the same weekday of the month (such as the second
    /// Tuesday) instead of the same date. A fifth one means the last.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_weekday: bool,
    /// With `by_weekday`: the last such weekday of the month, also when the
    /// first date is only the fourth.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub last: bool,
    #[serde(default)]
    pub ends: Ends,
}

mod weekdays {
    use jiff::civil::Weekday;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    const NAMES: [&str; 7] = ["mo", "tu", "we", "th", "fr", "sa", "su"];

    pub fn serialize<S: Serializer>(days: &[Weekday], out: S) -> Result<S::Ok, S::Error> {
        let names: Vec<&str> = days.iter().map(|d| NAMES[d.to_monday_zero_offset() as usize]).collect();
        names.serialize(out)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<Weekday>, D::Error> {
        let names = Vec::<String>::deserialize(input)?;
        let find = |name: &String| NAMES.iter().position(|n| n == name);
        Ok(names.iter().filter_map(find).filter_map(|i| Weekday::from_monday_zero_offset(i as i8).ok()).collect())
    }
}

impl Recurrence {
    pub fn new(every: Frequency) -> Self {
        Self { every, interval: 1, weekdays: Vec::new(), by_weekday: false, last: false, ends: Ends::Never }
    }

    /// Such as "Every 2 weeks on Mon and Thu, until 3 Mar 2027".
    pub fn describe(&self, first: Date) -> String {
        let interval = self.interval.max(1);
        let every = |count: u32, unit: &str| match count {
            1 => format!("Every {unit}"),
            _ => format!("Every {count} {unit}s"),
        };
        let mut text = match self.every {
            Frequency::Daily => every(interval, "day"),
            Frequency::Weekly => {
                let days: Vec<String> = self.days(first).iter().map(short_name).collect();
                format!("{} on {}", every(interval, "week"), list(&days))
            }
            Frequency::Monthly if self.by_weekday => {
                let nth = usize::try_from(self.nth(first) - 1).ok().and_then(|i| NTH.get(i)).unwrap_or(&"last");
                let which = format!("the {nth} {}", first.strftime("%A"));
                match interval % 12 {
                    0 => format!("{} on {which} of {}", every(interval / 12, "year"), first.strftime("%B")),
                    _ => format!("{} on {which}", every(interval, "month")),
                }
            }
            Frequency::Monthly => format!("{} on the {}", every(interval, "month"), ordinal(first.day())),
            Frequency::Yearly => format!("{} on {}", every(interval, "year"), first.strftime("%-d %b")),
        };
        match &self.ends {
            Ends::Never => {}
            Ends::On { date } => text.push_str(&date.strftime(", until %-d %b %Y").to_string()),
            Ends::After { count: 0 | 1 } => text.push_str(", once"),
            Ends::After { count } => text.push_str(&format!(", {count} times")),
        }
        text
    }

    /// The weekdays of a weekly rule, from Monday on.
    pub(super) fn days(&self, first: Date) -> Vec<Weekday> {
        let mut days = self.weekdays.clone();
        if days.is_empty() {
            days.push(first.weekday());
        }
        days.sort_unstable_by_key(|d| d.to_monday_zero_offset());
        days.dedup();
        days
    }

    /// Which of its weekday a rule by weekday takes in a month: 1 to 4, or
    /// `LAST`.
    pub(super) fn nth(&self, first: Date) -> i8 {
        match (first.day() - 1) / 7 + 1 {
            nth @ 1..=4 if !self.last => nth,
            _ => LAST,
        }
    }

    /// The rule with everything that it takes from `date` written down, as far as
    /// a rule can hold it.
    fn seen_from(&self, date: Date) -> Self {
        let last = if self.by_weekday { self.nth(date) == LAST } else { self.last };
        Self { last, ..self.clone() }
    }

    /// True when both rules say the same for `date`, apart from their ends.
    fn same_pattern(&self, other: &Self, date: Date) -> bool {
        let text = |rule: &Self| Self { ends: Ends::Never, ..rule.clone() }.describe(date);
        text(self) == text(other)
    }
}

const NTH: [&str; 4] = ["first", "second", "third", "fourth"];
pub(super) const LAST: i8 = -1;

fn short_name(day: &Weekday) -> String {
    format!("{day:?}").chars().take(3).collect()
}

fn offset(day: Weekday) -> i64 {
    i64::from(day.to_monday_zero_offset())
}

pub(super) fn is_last_of_its_weekday(date: Date) -> bool {
    date.day() + 7 > date.days_in_month()
}

fn list(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

fn ordinal(day: i8) -> String {
    let suffix = match day {
        1 | 21 | 31 => "st",
        2 | 22 => "nd",
        3 | 23 => "rd",
        _ => "th",
    };
    format!("{day}{suffix}")
}

fn plus(date: Date, days: i64) -> Option<Date> {
    date.checked_add(Span::new().try_days(days).ok()?).ok()
}

/// Like `plus`, but stops at the ends of the calendar.
fn plus_or_end(date: Date, days: i64) -> Date {
    plus(date, days).unwrap_or(if days < 0 { Date::MIN } else { Date::MAX })
}

fn days_between(from: Date, to: Date) -> i64 {
    from.duration_until(to).as_hours() / 24
}

/// Weeks begin on Monday.
fn weeks_between(from: Date, to: Date) -> i64 {
    (days_between(from, to) + offset(from.weekday())).div_euclid(7)
}

fn month_index(date: Date) -> i64 {
    i64::from(date.year()) * 12 + i64::from(date.month()) - 1
}

fn month_start(index: i64) -> Option<Date> {
    let year = i16::try_from(index.div_euclid(12)).ok()?;
    Date::new(year, index.rem_euclid(12) as i8 + 1, 1).ok()
}

fn month_length(index: i64) -> i8 {
    let year = index.div_euclid(12);
    match index.rem_euclid(12) {
        1 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        1 => 28,
        3 | 5 | 8 | 10 => 30,
        _ => 31,
    }
}

/// How a rule moves on: by days, by weeks with some weekdays, or by months with
/// a day or a weekday in each.
enum Pattern {
    Days,
    Weeks(Vec<Weekday>),
    Months(DayOfMonth),
}

enum DayOfMonth {
    Date(i8),
    Weekday(Weekday, i8),
}

/// The dates of one event. They are found in steps of the interval counted from
/// the first date, so any date is reached without walking there. A step holds
/// several dates in a weekly rule and none in a month without that day.
pub(super) struct Series {
    first: Date,
    pattern: Pattern,
    interval: i64,
    from: Date,
    until: Date,
}

impl Series {
    pub(super) fn of(event: &Event) -> Self {
        let first = event.when.first_date();
        event.repeats.as_ref().map_or_else(|| Self::once(first), |rule| Self::new(first, rule))
    }

    fn once(date: Date) -> Self {
        Self { first: date, pattern: Pattern::Days, interval: 1, from: date, until: date }
    }

    /// The dates of a rule as if it went on for ever.
    fn open(first: Date, rule: &Recurrence) -> Self {
        Self::new(first, &Recurrence { ends: Ends::Never, ..rule.clone() })
    }

    fn new(first: Date, rule: &Recurrence) -> Self {
        let (pattern, scale) = match rule.every {
            Frequency::Daily => (Pattern::Days, 1),
            Frequency::Weekly => (Pattern::Weeks(rule.days(first)), 1),
            Frequency::Monthly if rule.by_weekday => {
                (Pattern::Months(DayOfMonth::Weekday(first.weekday(), rule.nth(first))), 1)
            }
            Frequency::Monthly => (Pattern::Months(DayOfMonth::Date(first.day())), 1),
            Frequency::Yearly => (Pattern::Months(DayOfMonth::Date(first.day())), 12),
        };
        let interval = i64::from(rule.interval.max(1)) * scale;
        let mut series = Self { first, pattern, interval, from: first, until: Date::MAX };
        let Some(from) = series.nth(0) else { return Self::once(first) };
        series.from = from;
        series.until = match rule.ends {
            Ends::Never => Date::MAX,
            Ends::On { date } => date,
            Ends::After { count } => series.nth(u64::from(count.max(1)) - 1).unwrap_or(Date::MAX),
        };
        if series.until < from { Self::once(first) } else { series }
    }

    /// The step that `date` falls in or after.
    fn step_of(&self, date: Date) -> i64 {
        let passed = match &self.pattern {
            Pattern::Days => days_between(self.first, date),
            Pattern::Weeks(_) => weeks_between(self.first, date),
            Pattern::Months(_) => month_index(date) - month_index(self.first),
        };
        passed.div_euclid(self.interval).max(0)
    }

    fn step(&self, step: i64) -> Vec<Date> {
        let ahead = step.saturating_mul(self.interval);
        match &self.pattern {
            Pattern::Days => plus(self.first, ahead).into_iter().collect(),
            Pattern::Weeks(days) => {
                let monday = ahead.saturating_mul(7).saturating_sub(offset(self.first.weekday()));
                let ahead = days.iter().map(|d| monday.saturating_add(offset(*d))).filter(|a| *a >= 0);
                ahead.filter_map(|a| plus(self.first, a)).collect()
            }
            Pattern::Months(_) => self.in_month(month_index(self.first).saturating_add(ahead)).into_iter().collect(),
        }
    }

    fn in_month(&self, index: i64) -> Option<Date> {
        let Pattern::Months(day) = &self.pattern else { return None };
        let start = month_start(index)?;
        match day {
            DayOfMonth::Date(day) => Date::new(start.year(), start.month(), *day).ok(),
            DayOfMonth::Weekday(day, nth) => start.nth_weekday_of_month(*nth, *day).ok(),
        }
    }

    /// How many dates the steps before `step` hold.
    fn held_before(&self, step: i64) -> u64 {
        match &self.pattern {
            Pattern::Weeks(days) if step > 0 => self.step(0).len() as u64 + (step as u64 - 1) * days.len() as u64,
            Pattern::Months(DayOfMonth::Date(29..)) => {
                let (cycles, rest) = (step as u64 / self.cycle(), step as u64 % self.cycle());
                let whole = if cycles == 0 { 0 } else { cycles * self.steps_with_a_date().count() as u64 };
                whole + self.steps_with_a_date().take_while(|s| *s < rest).count() as u64
            }
            _ => step as u64,
        }
    }

    /// After so many steps the lengths of the months come in the same order
    /// again, because the calendar repeats itself every 400 years.
    fn cycle(&self) -> u64 {
        const MONTHS: u64 = 4800;
        let (mut a, mut b) = (MONTHS, self.interval as u64);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        MONTHS / a
    }

    /// The steps of the first cycle that have the 29th, 30th or 31st.
    fn steps_with_a_date(&self) -> impl Iterator<Item = u64> + '_ {
        let first = month_index(self.first);
        (0..self.cycle()).filter(move |s| self.first.day() <= month_length(first + *s as i64 * self.interval))
    }

    fn nth_step_with_a_date(&self, position: u64) -> Option<u64> {
        // That many steps are the least it takes, so this can be past the end.
        let ahead = i64::try_from(position).ok()?.checked_mul(self.interval)?;
        month_start(month_index(self.first).checked_add(ahead)?)?;
        let in_first_cycle = |position: u64| self.steps_with_a_date().nth(position as usize);
        if let Some(step) = in_first_cycle(position) {
            return Some(step);
        }
        let in_cycle = self.steps_with_a_date().count().max(1) as u64;
        Some(position / in_cycle * self.cycle() + in_first_cycle(position % in_cycle)?)
    }

    /// The date at a position, whether or not the rule ends before it.
    fn nth(&self, position: u64) -> Option<Date> {
        let (step, at) = match &self.pattern {
            Pattern::Months(DayOfMonth::Date(29..)) => (self.nth_step_with_a_date(position)?, 0),
            Pattern::Weeks(days) => {
                let (start, week) = (self.step(0).len() as u64, days.len() as u64);
                match position.checked_sub(start) {
                    None => (0, position),
                    Some(rest) => (rest / week + 1, rest % week),
                }
            }
            _ => (position, 0),
        };
        self.step(i64::try_from(step).ok()?).get(at as usize).copied()
    }

    /// How many dates come before `date`.
    fn position(&self, date: Date) -> u64 {
        let step = self.step_of(date);
        self.held_before(step) + self.step(step).iter().filter(|d| **d < date).count() as u64
    }

    pub(super) fn contains(&self, date: Date) -> bool {
        (self.from..=self.until).contains(&date) && self.step(self.step_of(date)).contains(&date)
    }

    fn dates(&self, from: Date, to: Date) -> impl Iterator<Item = Date> + '_ {
        let (from, to) = (from.max(self.from), to.min(self.until));
        let steps = if from <= to { self.step_of(from)..self.step_of(to) + 1 } else { 0..0 };
        steps.flat_map(|step| self.step(step)).filter(move |d| (from..=to).contains(d))
    }

    pub(super) fn first_date(&self) -> Date {
        self.from
    }

    pub(super) fn is_single(&self) -> bool {
        self.from == self.until
    }

    fn len(&self) -> u64 {
        self.position(self.until) + u64::from(self.contains(self.until))
    }

    /// The date of the last appearance, or `None` when it goes on for ever.
    fn final_date(&self) -> Option<Date> {
        (self.until < Date::MAX).then(|| self.nth(self.len().checked_sub(1)?)).flatten()
    }
}

/// The change on one date of a repeating event.
fn change_at(event: &Event, key: Date) -> Option<&Change> {
    event.repeats.as_ref().and_then(|_| event.changes.get(&key))
}

/// When the series itself puts the appearance at `key`.
pub(super) fn plain_when(event: &Event, key: Date) -> Option<When> {
    event.when.moved(days_between(event.when.first_date(), key))
}

/// The event as it is on one date, with the changes for that date. This is what
/// an editor shows and hands back to `edit_occurrence`. Its rule reads right for
/// that date. `None` when the event does not appear there.
pub fn appearance(event: &Event, key: Date) -> Option<Event> {
    if !Series::of(event).contains(key) {
        return None;
    }
    let repeats = event.repeats.as_ref().map(|rule| rule.seen_from(event.when.first_date()));
    let mut out = Event { when: plain_when(event, key)?, repeats, ..event.clone() };
    match change_at(event, key) {
        None => {}
        Some(Change::Skip) => return None,
        Some(Change::Edit { when, title, description, location }) => {
            out.when = when.clone();
            out.title = title.clone().unwrap_or(out.title);
            out.description = description.clone().unwrap_or(out.description);
            out.location = location.clone().unwrap_or(out.location);
        }
    }
    Some(out)
}

fn occurrence(event: &Event, key: Date, view: &TimeZone) -> Option<Occurrence> {
    let plain;
    let (when, title, location) = match change_at(event, key) {
        Some(Change::Skip) => return None,
        Some(Change::Edit { when, title, location, .. }) => (when, title.as_ref(), location.as_ref()),
        None => {
            plain = plain_when(event, key)?;
            (&plain, None, None)
        }
    };
    let (start, end) = when.span(view)?;
    Some(Occurrence {
        event: event.id.clone(),
        key,
        title: title.unwrap_or(&event.title).clone(),
        location: location.unwrap_or(&event.location).clone(),
        color: event.color,
        all_day: when.is_all_day(),
        start,
        end,
        repeats: event.repeats.is_some(),
    })
}

/// The start of a day, or the nearest moment that can be written.
fn midnight(date: Date, view: &TimeZone) -> Timestamp {
    let end = if date.year() < 0 { Timestamp::MIN } else { Timestamp::MAX };
    date.to_zoned_datetime(view.clone()).map_or(end, |z| z.timestamp())
}

/// Only a damaged event, such as one that lasts for centuries and starts every
/// day, comes near this.
const MAX_APPEARANCES: usize = 100_000;

/// Every appearance that overlaps `from..to` (whole days in `view`, `to` not
/// included), in order of start.
pub fn occurrences(event: &Event, from: Date, to: Date, view: &TimeZone) -> Vec<Occurrence> {
    let (begin, end) = (midnight(from, view), midnight(to, view));
    if from >= to {
        return Vec::new();
    }
    let series = Series::of(event);
    // Two days cover the largest distance between two zones.
    let reach = days_between(event.when.first_date(), event.when.last_date()).max(0) + 2;
    let plain = series.dates(plus_or_end(from, -reach), plus_or_end(to, 2)).filter(|d| change_at(event, *d).is_none());
    let changed = event.changes.keys().copied().filter(|d| change_at(event, *d).is_some() && series.contains(*d));
    let keys = changed.chain(plain).take(MAX_APPEARANCES);
    let mut out: Vec<Occurrence> = keys.filter_map(|key| occurrence(event, key, view)).collect();
    out.retain(|o| {
        let (start, stop) = (o.start.timestamp(), o.end.timestamp());
        start < end && (stop > begin || start >= begin)
    });
    out.sort_by_key(|o| (o.start.timestamp(), o.key));
    out
}

/// All events together, all-day ones first within a day. What began before
/// `from` counts as being on `from`.
pub fn agenda(events: &[Event], from: Date, to: Date, view: &TimeZone) -> Vec<Occurrence> {
    let mut out: Vec<Occurrence> = events.iter().flat_map(|e| occurrences(e, from, to, view)).collect();
    out.sort_by(|a, b| {
        let key = |o: &Occurrence| {
            (o.start.date().max(from), !o.all_day, o.start.timestamp(), Reverse(o.end.timestamp()), o.key)
        };
        key(a).cmp(&key(b)).then_with(|| a.title.cmp(&b.title)).then_with(|| a.event.cmp(&b.event))
    });
    out
}

/// Applies an edit to one date, that date and the ones after it, or all of
/// them. `edited` is the event as the person now wants it, with its `when` for
/// the appearance at `key`, as `appearance` gives it. Returns the events to
/// store: the first keeps the old id, a second one is a new series that starts
/// at `key`.
///
/// `This`: a new color, reminder, project or link does not fit in a change to
/// one date, so it makes the appearance an event of its own. The rule of
/// `edited` is not used.
///
/// `Following` and `All`: when the appearance moves by some days, the first
/// date, the weekdays of the rule, the dates in `changes` and an end date move
/// along, so that the series keeps its appearances and the changes stay with
/// the same ones. A monthly or yearly rule takes over the new day of the month.
/// Appearances that were moved by hand stay where they were put. A new pattern
/// means what `describe` says for the date of `edited`, also for the earlier
/// dates. An event whose rule gives no date at all loses the rule when it moves.
pub fn edit_occurrence(event: &Event, key: Date, scope: Scope, edited: &Event) -> Vec<Event> {
    let Some(rule) = &event.repeats else {
        return vec![Event { changes: BTreeMap::new(), ..with_identity(event, edited.clone()) }];
    };
    let Some(shown) = appearance(event, key) else { return vec![event.clone()] };
    match scope {
        Scope::This => edit_one(event, key, edited),
        Scope::Following => match split(event, rule, key) {
            Some((before, after)) => vec![before, revise(&after, key, &shown, edited)],
            None => vec![revise(event, key, &shown, edited)],
        },
        Scope::All => vec![revise(event, key, &shown, edited)],
    }
}

/// Removes one date, that date and the ones after it, or everything. `None`
/// means that nothing is left and the event should be deleted.
pub fn remove_occurrence(event: &Event, key: Date, scope: Scope) -> Option<Event> {
    let rule = event.repeats.as_ref()?;
    if scope == Scope::All {
        return None;
    }
    if !Series::of(event).contains(key) {
        return Some(event.clone());
    }
    if scope == Scope::Following {
        return split(event, rule, key).map(|(before, _)| before);
    }
    let mut left = event.clone();
    left.changes.insert(key, Change::Skip);
    has_appearances(&left).then_some(left)
}

fn with_identity(event: &Event, edited: Event) -> Event {
    Event { id: event.id.clone(), created: event.created, rev: event.rev, ..edited }
}

fn new_identity(event: Event) -> Event {
    Event { id: Id::new("e"), created: crate::time::now(), rev: 0, ..event }
}

pub(super) fn has_appearances(event: &Event) -> bool {
    let series = Series::of(event);
    let skipped = event.changes.iter().filter(|(key, change)| **change == Change::Skip && series.contains(**key));
    let skipped = skipped.count() as u64;
    skipped == 0 || series.len() > skipped
}

fn edit_one(event: &Event, key: Date, edited: &Event) -> Vec<Event> {
    let shared = |e: &Event| (e.color, e.reminders.clone(), e.project.clone(), e.links.clone(), e.extra.clone());
    if shared(event) != shared(edited) {
        let single = Event { repeats: None, changes: BTreeMap::new(), ..edited.clone() };
        return match remove_occurrence(event, key, Scope::This) {
            Some(rest) => vec![rest, new_identity(single)],
            None => vec![with_identity(event, single)],
        };
    }
    let own = |field: fn(&Event) -> &String| Some(field(edited)).filter(|text| *text != field(event)).cloned();
    let mut out = event.clone();
    out.set_change(key, edited.when.clone(), own(|e| &e.title), own(|e| &e.description), own(|e| &e.location));
    vec![out]
}

impl Event {
    /// Notes what is different at `key`, or nothing when nothing is.
    pub(super) fn set_change(
        &mut self,
        key: Date,
        when: When,
        title: Option<String>,
        description: Option<String>,
        location: Option<String>,
    ) {
        let same = plain_when(self, key).as_ref() == Some(&when);
        if same && title.is_none() && description.is_none() && location.is_none() {
            self.changes.remove(&key);
        } else {
            self.changes.insert(key, Change::Edit { when, title, description, location });
        }
    }
}

/// Cuts a series before `key`. `None` when nothing would be left before it.
fn split(event: &Event, rule: &Recurrence, key: Date) -> Option<(Event, Event)> {
    let passed = Series::of(event).position(key);
    let mut before = event.clone();
    let mut after = new_identity(Event { when: plain_when(event, key)?, ..event.clone() });
    after.changes = before.changes.split_off(&key);
    let (until, rest) = match rule.ends {
        Ends::After { count } => {
            let passed = u32::try_from(passed).ok()?;
            (Ends::After { count: passed }, Ends::After { count: count.max(1).saturating_sub(passed) })
        }
        ref ends => (Ends::On { date: plus(key, -1)? }, ends.clone()),
    };
    before.repeats = Some(Recurrence { ends: until, ..rule.clone() });
    after.repeats = Some(Recurrence { ends: rest, ..rule.seen_from(event.when.first_date()) });
    (passed > 0 && has_appearances(&before)).then_some((before, after))
}

/// The series after an edit of its appearance at `key`, which was `shown`.
fn revise(event: &Event, key: Date, shown: &Event, edited: &Event) -> Event {
    let text = |field: fn(&Event) -> &String| {
        let from = if field(edited) == field(shown) { event } else { edited };
        field(from).clone()
    };
    let mut out = Event {
        title: text(|e| &e.title),
        description: text(|e| &e.description),
        location: text(|e| &e.location),
        changes: BTreeMap::new(),
        ..with_identity(event, edited.clone())
    };
    let days = days_between(shown.when.first_date(), edited.when.first_date());
    let shift = Shift::new(event, key, days, shown, edited);
    let first = shift.first;
    let when = if shown.when.moved(days).as_ref() == Some(&edited.when) { &event.when } else { &edited.when };
    out.when = when.moved(days_between(when.first_date(), first)).unwrap_or_else(|| edited.when.clone());
    out.repeats = shift.rule.clone();
    if out.repeats.is_none() {
        if edited.repeats.is_some() {
            out.when = edited.when.clone();
        }
        return out;
    }
    let (old, new) = (Series::of(event), Series::of(&out));
    let seen = edited.when.first_date();
    // Under a new pattern the edited appearance goes by the date it is on.
    let home = if !shift.kept && new.contains(seen) { seen } else { shift.to };
    for (from, change) in event.changes.iter().filter(|(d, _)| old.contains(**d)) {
        let here = *from == key;
        let to = if here { Some(home) } else { shift.date(*from).filter(|d| *d != home) };
        let Some(to) = to.filter(|d| new.contains(*d)) else { continue };
        let Change::Edit { when, title, description, location } = change else {
            out.changes.insert(to, Change::Skip);
            continue;
        };
        let follows = plain_when(event, *from).as_ref() == Some(when);
        let when = match plain_when(&out, to) {
            _ if here => edited.when.clone(),
            Some(plain) if follows => plain,
            _ => when.clone(),
        };
        let own = |text: &Option<String>, field: fn(&Event) -> &String| {
            text.clone().filter(|t| t != field(&out) && !(here && field(edited) != field(shown)))
        };
        let (title, description, location) =
            (own(title, |e| &e.title), own(description, |e| &e.description), own(location, |e| &e.location));
        out.set_change(to, when, title, description, location);
    }
    out
}

/// How the dates of a series become the dates of the edited one.
struct Shift {
    first: Date,
    rule: Option<Recurrence>,
    old: Series,
    new: Series,
    from: Date,
    to: Date,
    /// The person did not touch the pattern, so every date has a new place.
    kept: bool,
}

impl Shift {
    /// The appearance at `key`, which was `shown`, moves by `days`.
    fn new(event: &Event, key: Date, days: i64, shown: &Event, edited: &Event) -> Self {
        let (first, to) = (event.when.first_date(), plus_or_end(key, days));
        let moved = plus(first, days).unwrap_or(first);
        let old = Series::of(event);
        let (Some(stored), Some(before), Some(after)) = (&event.repeats, &shown.repeats, &edited.repeats) else {
            return Self { first: moved, rule: None, old, new: Series::once(moved), from: key, to, kept: false };
        };
        let mut rule = after.clone();
        let untouched = rule.same_pattern(before, key);
        let kept = untouched && Series::open(first, stored).contains(key);
        let same_ends = rule.ends == before.ends;
        // The event only shows on its first date because its rule gives none.
        let empty = untouched && same_ends && !kept && days != 0;
        if same_ends {
            rule.ends = stored.ends.clone();
        }
        if kept {
            rule = Recurrence { ends: rule.ends, ..stored.clone() };
            if rule.by_weekday && days != 0 {
                rule.last = to.day() > 28 || (rule.nth(first) == LAST && is_last_of_its_weekday(to));
            }
        }
        let weekly = [rule.every, before.every] == [Frequency::Weekly; 2];
        if weekly && rule.days(key) == before.days(key) {
            rule.weekdays = rule.weekdays.iter().map(|d| d.wrapping_add(days)).collect();
        }
        let seen = edited.when.first_date();
        let start = moved.min(seen);
        let first = if kept {
            if days == 0 { Some(first) } else { new_first(first, key, to, &rule, Date::MIN) }
        } else if untouched {
            Some(moved)
        } else if rule.describe(start) == rule.describe(seen) {
            Some(start)
        } else {
            rule = rule.seen_from(seen);
            if rule.every == Frequency::Weekly {
                rule.weekdays = rule.days(seen);
            }
            new_first(start, seen, seen, &rule, start)
        }
        .unwrap_or(moved);
        let new = Series::open(first, &rule);
        let mut shift = Self { first, rule: None, old, new, from: key, to, kept };
        if kept && same_ends && days != 0 {
            rule.ends = shift.ends(&rule);
        }
        shift.rule = (!empty).then_some(rule);
        shift
    }

    /// The end of the edited series. An end date only moves when the series
    /// would lose or gain an appearance, and a count only grows when the edited
    /// appearance would not be reached.
    fn ends(&self, rule: &Recurrence) -> Ends {
        match rule.ends {
            Ends::Never => Ends::Never,
            Ends::After { count } => {
                let reached = u32::try_from(self.new.position(self.to) + 1).unwrap_or(count);
                Ends::After { count: count.max(reached) }
            }
            Ends::On { date } => match self.old.final_date().and_then(|last| self.date(last)) {
                Some(last) if Series::new(self.first, rule).final_date() != Some(last) => Ends::On { date: last },
                _ => Ends::On { date: date.max(self.to) },
            },
        }
    }

    fn date(&self, date: Date) -> Option<Date> {
        if !self.kept {
            return plus(date, days_between(self.from, self.to));
        }
        match self.new.pattern {
            Pattern::Months(_) => self.new.in_month(month_index(date) + month_index(self.to) - month_index(self.from)),
            _ => {
                let ahead = self.old.position(date) + self.new.position(self.to);
                self.new.nth(ahead.checked_sub(self.old.position(self.from))?)
            }
        }
    }
}

/// Where a series starts when its appearance at `key` moves to `to`: as many
/// days or months further, not before `earliest`, and so that it still meets
/// `to`.
fn new_first(first: Date, key: Date, to: Date, rule: &Recurrence, earliest: Date) -> Option<Date> {
    let there = Series::open(to, rule);
    let moved = plus(first, days_between(key, to));
    match there.pattern {
        Pattern::Days => moved,
        Pattern::Weeks(_) => {
            let moved = moved?;
            let weeks = weeks_between(moved, to).rem_euclid(there.interval);
            if weeks == 0 { Some(moved) } else { plus(moved, weeks * 7 - offset(moved.weekday())) }
        }
        Pattern::Months(_) => {
            let to = month_index(to);
            let start = month_index(first) + to - month_index(key);
            let start = start + (to - start).rem_euclid(there.interval);
            let mut months = (0..).map(|n| start + n * there.interval).take_while(|m| *m <= to);
            months.find_map(|m| there.in_month(m).filter(|date| *date >= earliest))
        }
    }
}

/// A reminder that is due.
#[derive(Clone, Debug, PartialEq)]
pub struct Due {
    pub event: Id,
    pub occurrence: Occurrence,
    pub at: Timestamp,
}

/// Reminders with `after < at <= until`, in order. The minutes are counted back
/// from the start, or for an all-day event from 09:00 on its first day in
/// `view`.
pub fn reminders(events: &[Event], after: Timestamp, until: Timestamp, view: &TimeZone) -> Vec<Due> {
    let mut out = Vec::new();
    if after >= until {
        return out;
    }
    for event in events {
        let mut wanted = event.reminders.clone();
        wanted.sort_unstable();
        wanted.dedup();
        for Reminder(minutes) in wanted {
            let before = SignedDuration::from_secs(i64::from(minutes) * 60);
            let day =
                |at: Timestamp| at.checked_add(before).unwrap_or(Timestamp::MAX).to_zoned_datetime(view.clone()).date();
            for occurrence in occurrences(event, day(after), plus_or_end(day(until), 1), view) {
                let at = reminder_base(&occurrence).and_then(|start| start.checked_sub(before).ok());
                if let Some(at) = at.filter(|at| after < *at && *at <= until) {
                    out.push(Due { event: event.id.clone(), occurrence, at });
                }
            }
        }
    }
    out.sort_by_key(|due| (due.at, due.occurrence.start.timestamp()));
    out
}

pub(super) const REMINDER_HOUR: i8 = 9;

fn reminder_base(occurrence: &Occurrence) -> Option<Timestamp> {
    if !occurrence.all_day {
        return Some(occurrence.start.timestamp());
    }
    let morning = occurrence.start.date().at(REMINDER_HOUR, 0, 0, 0);
    morning.to_zoned_datetime(occurrence.start.time_zone().clone()).ok().map(|z| z.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::Tint;
    use jiff::civil::date;
    use std::time::{Duration, Instant};

    const NEW_YORK: &str = "America/New_York";
    const BERLIN: &str = "Europe/Berlin";
    const LORD_HOWE: &str = "Australia/Lord_Howe";
    const KOLKATA: &str = "Asia/Kolkata";

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    fn timed(start: &str, end: &str, zone: &str) -> When {
        When::Time { start: start.parse().unwrap(), end: end.parse().unwrap(), zone: zone.into() }
    }

    fn day(text: &str) -> Date {
        text.parse().unwrap()
    }

    fn all_day(first: &str, last: &str) -> When {
        When::Day { first: day(first), last: day(last) }
    }

    fn event(when: When, rule: Recurrence) -> Event {
        Event { repeats: Some(rule), ..Event::new("Meeting", when) }
    }

    /// An hour from 09:00 in Berlin.
    fn at_nine(first: &str, rule: Recurrence) -> Event {
        event(timed(&format!("{first}T09:00"), &format!("{first}T10:00"), BERLIN), rule)
    }

    fn every(every: Frequency) -> Recurrence {
        Recurrence::new(every)
    }

    fn weekly(days: &[Weekday]) -> Recurrence {
        Recurrence { weekdays: days.to_vec(), ..every(Frequency::Weekly) }
    }

    fn times(count: u32, rule: Recurrence) -> Recurrence {
        Recurrence { ends: Ends::After { count }, ..rule }
    }

    fn until(date: &str, rule: Recurrence) -> Recurrence {
        Recurrence { ends: Ends::On { date: day(date) }, ..rule }
    }

    fn found(event: &Event, from: &str, to: &str) -> Vec<Occurrence> {
        occurrences(event, day(from), day(to), &event.when.zone())
    }

    fn keys(event: &Event, from: &str, to: &str) -> Vec<String> {
        found(event, from, to).iter().map(|o| o.key.to_string()).collect()
    }

    fn starts(event: &Event, from: &str, to: &str, view: &str) -> Vec<String> {
        let found = occurrences(event, day(from), day(to), &zone(view));
        found.iter().map(|o| o.start.strftime("%Y-%m-%d %H:%M %:z").to_string()).collect()
    }

    fn moved(event: &Event, key: &str, days: i64) -> Event {
        let shown = appearance(event, day(key)).unwrap();
        Event { when: shown.when.moved(days).unwrap(), ..shown }
    }

    fn renamed(event: &Event, key: &str, title: &str) -> Event {
        Event { title: title.into(), ..appearance(event, day(key)).unwrap() }
    }

    #[test]
    fn a_meeting_keeps_its_wall_clock_time_across_both_clock_changes() {
        for (name, date, expected) in [
            (NEW_YORK, "2026-03-07", ["2026-03-07 09:00 -05:00", "2026-03-08 09:00 -04:00"]),
            (NEW_YORK, "2026-10-31", ["2026-10-31 09:00 -04:00", "2026-11-01 09:00 -05:00"]),
            (BERLIN, "2026-03-28", ["2026-03-28 09:00 +01:00", "2026-03-29 09:00 +02:00"]),
            (BERLIN, "2026-10-24", ["2026-10-24 09:00 +02:00", "2026-10-25 09:00 +01:00"]),
            (LORD_HOWE, "2026-04-04", ["2026-04-04 09:00 +11:00", "2026-04-05 09:00 +10:30"]),
            (LORD_HOWE, "2026-10-03", ["2026-10-03 09:00 +10:30", "2026-10-04 09:00 +11:00"]),
            (KOLKATA, "2026-03-28", ["2026-03-28 09:00 +05:30", "2026-03-29 09:00 +05:30"]),
        ] {
            let when = timed(&format!("{date}T09:00"), &format!("{date}T10:00"), name);
            let daily = event(when, times(2, every(Frequency::Daily)));
            assert_eq!(starts(&daily, "2026-01-01", "2027-01-01", name), expected);
        }
    }

    #[test]
    fn a_time_that_the_clocks_skip_moves_forward_and_keeps_its_length() {
        for (name, date, start, end) in [
            (NEW_YORK, "2026-03-08", "03:30 -04:00", "04:00 -04:00"),
            (BERLIN, "2026-03-29", "03:30 +02:00", "04:00 +02:00"),
        ] {
            let before = day(date).yesterday().unwrap();
            let when = timed(&format!("{before}T02:30"), &format!("{before}T03:00"), name);
            let daily = event(when, every(Frequency::Daily));
            let found = occurrences(&daily, day(date), day(date).tomorrow().unwrap(), &zone(name));
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].start.strftime("%H:%M %:z").to_string(), start);
            assert_eq!(found[0].end.strftime("%H:%M %:z").to_string(), end);
        }
        let when = timed("2026-10-03T02:15", "2026-10-03T03:00", LORD_HOWE);
        let daily = event(when, every(Frequency::Daily));
        assert_eq!(starts(&daily, "2026-10-04", "2026-10-05", LORD_HOWE), ["2026-10-04 02:45 +11:00"]);
    }

    #[test]
    fn an_event_in_a_repeated_hour_happens_once() {
        for (name, date, time, expected) in [
            (NEW_YORK, "2026-11-01", "01:30", "2026-11-01 01:30 -04:00"),
            (BERLIN, "2026-10-25", "02:30", "2026-10-25 02:30 +02:00"),
            (LORD_HOWE, "2026-04-05", "01:45", "2026-04-05 01:45 +11:00"),
        ] {
            let when = timed(&format!("2026-01-01T{time}"), &format!("2026-01-01T{time}"), name);
            let daily = event(when, every(Frequency::Daily));
            assert_eq!(starts(&daily, date, &day(date).tomorrow().unwrap().to_string(), name), [expected]);
        }
    }

    #[test]
    fn another_zone_shows_the_same_moments_on_its_own_days() {
        let when = timed("2026-03-02T21:00", "2026-03-02T22:00", NEW_YORK);
        let weekly = event(when, every(Frequency::Weekly));
        let seen = starts(&weekly, "2026-03-01", "2026-04-07", BERLIN);
        let expected = ["2026-03-03 03:00", "2026-03-10 02:00", "2026-03-17 02:00", "2026-03-24 02:00"];
        assert_eq!(seen[..4].iter().map(|s| &s[..16]).collect::<Vec<_>>(), expected);
        assert_eq!(seen[4..], ["2026-03-31 03:00 +02:00"]);
        assert_eq!(starts(&weekly, "2026-03-02", "2026-03-03", BERLIN), [""; 0]);
        assert_eq!(starts(&weekly, "2026-03-03", "2026-03-04", KOLKATA), ["2026-03-03 07:30 +05:30"]);
        let far = event(timed("2026-03-02T23:30", "2026-03-02T23:45", "Pacific/Niue"), every(Frequency::Weekly));
        assert_eq!(starts(&far, "2026-03-04", "2026-03-05", "Pacific/Kiritimati"), ["2026-03-04 00:30 +14:00"]);
    }

    #[test]
    fn all_day_events_stay_on_their_date_in_every_zone() {
        let trip = event(all_day("2026-03-07", "2026-03-08"), every(Frequency::Weekly));
        for name in [NEW_YORK, BERLIN, LORD_HOWE, KOLKATA, "Pacific/Niue", "Pacific/Kiritimati"] {
            let found = occurrences(&trip, day("2026-03-08"), day("2026-03-09"), &zone(name));
            assert_eq!(found.len(), 1, "{name}");
            assert_eq!(found[0].start.datetime(), date(2026, 3, 7).at(0, 0, 0, 0));
            assert_eq!(found[0].end.datetime(), date(2026, 3, 9).at(0, 0, 0, 0));
            assert!(occurrences(&trip, day("2026-03-09"), day("2026-03-14"), &zone(name)).is_empty());
        }
    }

    #[test]
    fn weeks_are_counted_from_the_monday_of_the_first_date() {
        let rule = Recurrence { interval: 2, ..weekly(&[Weekday::Thursday, Weekday::Monday, Weekday::Sunday]) };
        let meeting = at_nine("2026-12-24", rule);
        assert_eq!(
            keys(&meeting, "2026-12-01", "2027-02-01"),
            [
                "2026-12-24",
                "2026-12-27",
                "2027-01-04",
                "2027-01-07",
                "2027-01-10",
                "2027-01-18",
                "2027-01-21",
                "2027-01-24"
            ]
        );
    }

    #[test]
    fn a_first_date_outside_the_weekdays_is_not_an_appearance() {
        let meeting = at_nine("2026-12-23", times(3, weekly(&[Weekday::Monday, Weekday::Tuesday])));
        assert_eq!(keys(&meeting, "2026-12-01", "2027-12-01"), ["2026-12-28", "2026-12-29", "2027-01-04"]);
    }

    #[test]
    fn months_without_the_day_are_left_out() {
        let monthly = at_nine("2026-10-31", every(Frequency::Monthly));
        let expected = ["2026-10-31", "2026-12-31", "2027-01-31", "2027-03-31", "2027-05-31"];
        assert_eq!(keys(&monthly, "2026-01-01", "2027-06-01"), expected);
        let monthly = at_nine("2026-12-30", times(4, every(Frequency::Monthly)));
        assert_eq!(
            keys(&monthly, "2026-01-01", "2030-01-01"),
            ["2026-12-30", "2027-01-30", "2027-03-30", "2027-04-30"]
        );
        let yearly = at_nine("2096-02-29", times(3, every(Frequency::Yearly)));
        assert_eq!(keys(&yearly, "2090-01-01", "2200-01-01"), ["2096-02-29", "2104-02-29", "2108-02-29"]);
    }

    #[test]
    fn a_month_can_repeat_by_weekday() {
        let by_weekday = Recurrence { by_weekday: true, ..every(Frequency::Monthly) };
        let second = at_nine("2026-12-08", by_weekday.clone());
        assert_eq!(keys(&second, "2026-12-01", "2027-04-01"), ["2026-12-08", "2027-01-12", "2027-02-09", "2027-03-09"]);
        let fifth = at_nine("2026-12-29", by_weekday.clone());
        assert_eq!(keys(&fifth, "2026-12-01", "2027-04-01"), ["2026-12-29", "2027-01-26", "2027-02-23", "2027-03-30"]);
        let fourth = at_nine("2027-01-26", by_weekday.clone());
        assert_eq!(keys(&fourth, "2027-01-01", "2027-04-01"), ["2027-01-26", "2027-02-23", "2027-03-23"]);
        let last = at_nine("2027-01-26", Recurrence { last: true, ..by_weekday });
        assert_eq!(keys(&last, "2027-01-01", "2027-04-01"), ["2027-01-26", "2027-02-23", "2027-03-30"]);
    }

    #[test]
    fn the_end_date_is_included_and_removed_dates_count() {
        let daily = at_nine("2026-12-24", until("2026-12-26", every(Frequency::Daily)));
        assert_eq!(keys(&daily, "2026-01-01", "2028-01-01"), ["2026-12-24", "2026-12-25", "2026-12-26"]);
        let mut daily = at_nine("2026-12-24", times(3, every(Frequency::Daily)));
        daily.changes.insert(day("2026-12-25"), Change::Skip);
        assert_eq!(keys(&daily, "2026-01-01", "2028-01-01"), ["2026-12-24", "2026-12-26"]);
    }

    #[test]
    fn a_rule_without_any_date_leaves_the_event_where_it_is() {
        for rule in [
            times(0, every(Frequency::Daily)),
            until("2026-12-01", every(Frequency::Daily)),
            until("2026-12-27", weekly(&[Weekday::Monday])),
        ] {
            assert_eq!(keys(&at_nine("2026-12-24", rule), "2026-01-01", "2028-01-01"), ["2026-12-24"]);
        }
        let zero = at_nine("2026-12-24", Recurrence { interval: 0, ..times(2, every(Frequency::Weekly)) });
        assert_eq!(keys(&zero, "2026-01-01", "2028-01-01"), ["2026-12-24", "2026-12-31"]);
    }

    #[test]
    fn a_date_far_from_the_start_is_found_at_once() {
        let rules = [
            every(Frequency::Daily),
            weekly(&[Weekday::Monday, Weekday::Friday]),
            every(Frequency::Monthly),
            Recurrence { by_weekday: true, ..every(Frequency::Monthly) },
            every(Frequency::Yearly),
        ];
        let begin = Instant::now();
        for rule in rules {
            for ends in [Ends::Never, Ends::After { count: 40_000 }, Ends::On { date: date(9000, 1, 1) }] {
                let long = at_nine("1996-01-31", Recurrence { ends, ..rule.clone() });
                assert!(!found(&long, "2100-01-01", "2101-02-01").is_empty(), "{long:?}");
                for _ in 0..20 {
                    found(&long, "2150-01-01", "2150-02-01");
                }
            }
        }
        assert!(begin.elapsed() < Duration::from_secs(2), "{:?}", begin.elapsed());
    }

    #[test]
    fn the_edges_of_the_calendar_do_no_harm() {
        let rules = [Frequency::Daily, Frequency::Weekly, Frequency::Monthly, Frequency::Yearly].map(every);
        for rule in rules {
            for interval in [0, 1, 12, u32::MAX] {
                for ends in [Ends::Never, Ends::After { count: u32::MAX }, Ends::On { date: Date::MAX }] {
                    let rule = Recurrence { interval, ends, by_weekday: interval == 12, ..rule.clone() };
                    for first in [Date::MIN, date(2024, 2, 29), Date::MAX] {
                        let time = first.at(23, 0, 0, 0);
                        for when in [
                            When::Day { first, last: first },
                            When::Time { start: time, end: time, zone: "UTC".into() },
                        ] {
                            let edge = event(when, rule.clone());
                            occurrences(&edge, date(9999, 12, 1), Date::MAX, &zone(NEW_YORK));
                            occurrences(&edge, Date::MIN, date(-9999, 1, 5), &zone(KOLKATA));
                            let edited = Event { title: "New".into(), ..edge.clone() };
                            for scope in [Scope::This, Scope::Following, Scope::All] {
                                edit_occurrence(&edge, first, scope, &edited);
                                remove_occurrence(&edge, first, scope);
                            }
                            let day_long = SignedDuration::from_hours(24);
                            for start in [Timestamp::MIN, Timestamp::MAX - day_long] {
                                reminders(std::slice::from_ref(&edge), start, start + day_long, &zone(BERLIN));
                            }
                        }
                    }
                }
            }
        }
        let endless = event(all_day("0001-01-01", "8000-01-01"), every(Frequency::Daily));
        assert_eq!(found(&endless, "2026-12-24", "2026-12-25").len(), MAX_APPEARANCES);
        let single = Event::new("Party", all_day("2026-12-24", "2026-12-24"));
        assert_eq!(found(&single, "2026-12-24", "2026-12-24").len(), 0);
        assert_eq!(found(&single, "2026-12-25", "2026-12-24").len(), 0);
        assert_eq!(occurrences(&single, Date::MIN, Date::MAX, &zone(BERLIN)).len(), 1);
    }

    #[test]
    fn appearances_that_reach_into_the_range_are_found() {
        let night = event(timed("2026-12-20T22:00", "2026-12-21T06:00", BERLIN), every(Frequency::Weekly));
        assert_eq!(keys(&night, "2026-12-21", "2026-12-22"), ["2026-12-20"]);
        let ends_at_midnight = event(timed("2026-12-20T22:00", "2026-12-21T00:00", BERLIN), every(Frequency::Weekly));
        assert!(keys(&ends_at_midnight, "2026-12-21", "2026-12-22").is_empty());
        let moment = event(timed("2026-12-20T00:00", "2026-12-20T00:00", BERLIN), every(Frequency::Weekly));
        assert_eq!(keys(&moment, "2026-12-20", "2026-12-21"), ["2026-12-20"]);
        let long = event(all_day("2026-01-01", "2026-01-10"), every(Frequency::Weekly));
        assert_eq!(keys(&long, "2026-01-09", "2026-01-10"), ["2026-01-01", "2026-01-08"]);
    }

    #[test]
    fn a_moved_appearance_is_found_where_it_is_now() {
        let meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        let edited = &edit_occurrence(&meeting, day("2026-12-08"), Scope::This, &moved(&meeting, "2026-12-08", 200))[0];
        assert_eq!(keys(edited, "2026-12-01", "2026-12-20"), ["2026-12-01", "2026-12-15"]);
        let there = starts(edited, "2027-06-26", "2027-06-27", BERLIN);
        assert_eq!(there, ["2027-06-26 09:00 +02:00"]);
        assert_eq!(found(edited, "2027-06-26", "2027-06-27")[0].key, day("2026-12-08"));
    }

    #[test]
    fn rules_read_as_plain_sentences() {
        let first = day("2026-12-24");
        let by_weekday = Recurrence { by_weekday: true, ..every(Frequency::Monthly) };
        let two = |rule: Recurrence| Recurrence { interval: 2, ..rule };
        for (rule, first, text) in [
            (
                two(until("2027-03-03", weekly(&[Weekday::Thursday, Weekday::Monday]))),
                first,
                "Every 2 weeks on Mon and Thu, until 3 Mar 2027",
            ),
            (every(Frequency::Weekly), first, "Every week on Thu"),
            (weekly(&[Weekday::Sunday, Weekday::Monday, Weekday::Friday]), first, "Every week on Mon, Fri and Sun"),
            (by_weekday.clone(), day("2026-12-08"), "Every month on the second Tuesday"),
            (by_weekday.clone(), day("2026-12-29"), "Every month on the last Tuesday"),
            (
                Recurrence { interval: 12, ..by_weekday.clone() },
                day("2026-11-26"),
                "Every year on the fourth Thursday of November",
            ),
            (Recurrence { last: true, ..by_weekday }, day("2026-11-24"), "Every month on the last Tuesday"),
            (times(5, every(Frequency::Daily)), first, "Every day, 5 times"),
            (times(1, two(every(Frequency::Daily))), first, "Every 2 days, once"),
            (every(Frequency::Monthly), day("2026-12-31"), "Every month on the 31st"),
            (two(every(Frequency::Monthly)), day("2026-12-12"), "Every 2 months on the 12th"),
            (every(Frequency::Yearly), day("2028-02-29"), "Every year on 29 Feb"),
        ] {
            assert_eq!(rule.describe(first), text);
        }
    }

    #[test]
    fn one_date_can_be_changed_and_changed_back() {
        let meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        let key = day("2026-12-08");
        let changed = edit_occurrence(&meeting, key, Scope::This, &renamed(&meeting, "2026-12-08", "Review")).remove(0);
        assert_eq!(
            found(&changed, "2026-12-08", "2026-12-16").iter().map(|o| &o.title[..]).collect::<Vec<_>>(),
            ["Review", "Meeting"]
        );
        assert_eq!(changed.changes.len(), 1);
        let back = edit_occurrence(&changed, key, Scope::This, &renamed(&changed, "2026-12-08", "Meeting")).remove(0);
        assert_eq!(back, meeting);
    }

    #[test]
    fn a_change_that_one_date_cannot_hold_makes_an_event_of_its_own() {
        let meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        let red = Event { color: Tint::Red, ..appearance(&meeting, day("2026-12-08")).unwrap() };
        let out = edit_occurrence(&meeting, day("2026-12-08"), Scope::This, &red);
        assert_eq!((out.len(), &out[0].id), (2, &meeting.id));
        assert_eq!(keys(&out[0], "2026-12-01", "2026-12-16"), ["2026-12-01", "2026-12-15"]);
        assert_eq!(keys(&out[1], "2026-01-01", "2030-01-01"), ["2026-12-08"]);
        assert_eq!((out[1].color, out[1].id == meeting.id), (Tint::Red, false));
    }

    #[test]
    fn an_edit_of_the_following_dates_splits_the_series() {
        let mut meeting = at_nine("2026-12-01", times(6, every(Frequency::Weekly)));
        meeting.changes.insert(day("2026-12-08"), Change::Skip);
        meeting.changes.insert(day("2026-12-29"), Change::Skip);
        let key = day("2026-12-15");
        let out = edit_occurrence(&meeting, key, Scope::Following, &moved(&meeting, "2026-12-15", 1));
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id, meeting.id);
        assert_ne!(out[1].id, meeting.id);
        assert_eq!(keys(&out[0], "2026-01-01", "2030-01-01"), ["2026-12-01"]);
        assert_eq!(out[1].when.first_date(), day("2026-12-16"));
        assert_eq!(keys(&out[1], "2026-01-01", "2030-01-01"), ["2026-12-16", "2026-12-23", "2027-01-06"]);
    }

    #[test]
    fn a_new_rule_for_the_following_dates_leaves_the_earlier_ones() {
        let meeting = at_nine("2026-12-01", until("2027-01-12", every(Frequency::Weekly)));
        let mut edited = appearance(&meeting, day("2026-12-15")).unwrap();
        edited.repeats = Some(times(3, every(Frequency::Daily)));
        let out = edit_occurrence(&meeting, day("2026-12-15"), Scope::Following, &edited);
        assert_eq!(keys(&out[0], "2026-01-01", "2030-01-01"), ["2026-12-01", "2026-12-08"]);
        assert_eq!(keys(&out[1], "2026-01-01", "2030-01-01"), ["2026-12-15", "2026-12-16", "2026-12-17"]);
        edited.repeats = None;
        let out = edit_occurrence(&meeting, day("2026-12-15"), Scope::Following, &edited);
        assert_eq!(keys(&out[1], "2026-01-01", "2030-01-01"), ["2026-12-15"]);
    }

    #[test]
    fn the_following_dates_of_the_first_one_are_all() {
        let mut meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        let out =
            edit_occurrence(&meeting, day("2026-12-01"), Scope::Following, &renamed(&meeting, "2026-12-01", "New"));
        assert_eq!((out.len(), &out[0].id, &out[0].title[..]), (1, &meeting.id, "New"));
        meeting.changes.insert(day("2026-12-01"), Change::Skip);
        let out =
            edit_occurrence(&meeting, day("2026-12-08"), Scope::Following, &renamed(&meeting, "2026-12-08", "New"));
        assert_eq!((out.len(), &out[0].id), (1, &meeting.id));
        assert_eq!(keys(&out[0], "2026-12-01", "2026-12-20"), ["2026-12-08", "2026-12-15"]);
    }

    #[test]
    fn the_last_weekday_of_the_month_stays_the_last_after_a_split() {
        let meeting = at_nine("2026-12-29", Recurrence { by_weekday: true, ..every(Frequency::Monthly) });
        let out =
            edit_occurrence(&meeting, day("2027-01-26"), Scope::Following, &renamed(&meeting, "2027-01-26", "New"));
        assert_eq!(keys(&out[1], "2027-01-01", "2027-04-01"), ["2027-01-26", "2027-02-23", "2027-03-30"]);
    }

    #[test]
    fn moving_all_dates_from_a_later_one_shifts_days_and_changes() {
        let mut meeting = at_nine("2026-11-30", until("2026-12-31", weekly(&[Weekday::Monday, Weekday::Thursday])));
        meeting.changes.insert(day("2026-12-10"), Change::Skip);
        let title = Change::Edit {
            when: timed("2026-12-14T09:00", "2026-12-14T10:00", BERLIN),
            title: Some("Review".into()),
            description: None,
            location: None,
        };
        meeting.changes.insert(day("2026-12-14"), title);
        let by_hand = timed("2026-12-19T15:00", "2026-12-19T16:00", BERLIN);
        let put = Change::Edit { when: by_hand.clone(), title: None, description: None, location: None };
        meeting.changes.insert(day("2026-12-17"), put);

        let mut edited = moved(&meeting, "2026-12-07", 1);
        edited.when = timed("2026-12-08T11:00", "2026-12-08T12:30", BERLIN);
        let out = edit_occurrence(&meeting, day("2026-12-07"), Scope::All, &edited);
        assert_eq!((out.len(), &out[0].id), (1, &meeting.id));
        assert_eq!(out[0].when, timed("2026-12-01T11:00", "2026-12-01T12:30", BERLIN));
        assert_eq!(
            keys(&out[0], "2026-01-01", "2030-01-01"),
            [
                "2026-12-01",
                "2026-12-04",
                "2026-12-08",
                "2026-12-15",
                "2026-12-18",
                "2026-12-22",
                "2026-12-25",
                "2026-12-29",
                "2027-01-01"
            ]
        );
        let shown = |key: &str| appearance(&out[0], day(key)).unwrap();
        assert_eq!(shown("2026-12-15").title, "Review");
        assert_eq!(shown("2026-12-15").when, timed("2026-12-15T11:00", "2026-12-15T12:30", BERLIN));
        assert_eq!(shown("2026-12-18").when, by_hand);
        assert_eq!(out[0].changes.get(&day("2026-12-11")), Some(&Change::Skip));
    }

    #[test]
    fn moving_all_dates_of_a_month_follows_the_edited_one() {
        let by_weekday = Recurrence { by_weekday: true, ..every(Frequency::Monthly) };
        let mut second_tuesday = at_nine("2027-01-12", by_weekday);
        second_tuesday.changes.insert(day("2027-06-08"), Change::Skip);
        let out =
            edit_occurrence(&second_tuesday, day("2027-02-09"), Scope::All, &moved(&second_tuesday, "2027-02-09", 1))
                .remove(0);
        assert_eq!(
            keys(&out, "2027-01-01", "2027-08-01"),
            ["2027-01-13", "2027-02-10", "2027-03-10", "2027-04-14", "2027-05-12", "2027-07-14"]
        );

        let monthly = at_nine("2027-01-28", times(3, every(Frequency::Monthly)));
        let out = edit_occurrence(&monthly, day("2027-02-28"), Scope::All, &moved(&monthly, "2027-02-28", 5)).remove(0);
        assert_eq!(keys(&out, "2027-01-01", "2028-01-01"), ["2027-02-05", "2027-03-05", "2027-04-05"]);
    }

    #[test]
    fn a_new_title_for_all_dates_reaches_the_edited_one() {
        let mut meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        for (key, title) in [("2026-12-08", "One"), ("2026-12-15", "Two")] {
            meeting = edit_occurrence(&meeting, day(key), Scope::This, &renamed(&meeting, key, title)).remove(0);
        }
        let out =
            edit_occurrence(&meeting, day("2026-12-08"), Scope::All, &renamed(&meeting, "2026-12-08", "New")).remove(0);
        let titles: Vec<String> = found(&out, "2026-12-01", "2026-12-23").into_iter().map(|o| o.title).collect();
        assert_eq!(titles, ["New", "New", "Two", "New"]);
    }

    #[test]
    fn an_edit_of_a_date_moved_by_hand_leaves_the_series_in_place() {
        let mut meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        meeting =
            edit_occurrence(&meeting, day("2026-12-08"), Scope::This, &moved(&meeting, "2026-12-08", 2)).remove(0);
        let out =
            edit_occurrence(&meeting, day("2026-12-08"), Scope::All, &renamed(&meeting, "2026-12-08", "New")).remove(0);
        assert_eq!(out, Event { title: "New".into(), ..meeting });
    }

    #[test]
    fn a_date_moved_by_hand_lands_where_it_is_dropped_next() {
        let mut meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        meeting =
            edit_occurrence(&meeting, day("2026-12-08"), Scope::This, &moved(&meeting, "2026-12-08", 2)).remove(0);
        let shown = |event: &Event| starts(event, "2026-12-01", "2026-12-20", BERLIN);
        let all = edit_occurrence(&meeting, day("2026-12-08"), Scope::All, &moved(&meeting, "2026-12-08", 2));
        assert_eq!(shown(&all[0]), ["2026-12-03 09:00 +01:00", "2026-12-12 09:00 +01:00", "2026-12-17 09:00 +01:00"]);
        let following =
            edit_occurrence(&meeting, day("2026-12-08"), Scope::Following, &moved(&meeting, "2026-12-08", 2));
        assert_eq!(shown(&following[1]), ["2026-12-12 09:00 +01:00", "2026-12-17 09:00 +01:00"]);
        let mut later = appearance(&meeting, day("2026-12-08")).unwrap();
        later.when = timed("2026-12-10T11:00", "2026-12-10T12:00", BERLIN);
        let all = edit_occurrence(&meeting, day("2026-12-08"), Scope::All, &later);
        assert_eq!(shown(&all[0]), ["2026-12-01 11:00 +01:00", "2026-12-10 11:00 +01:00", "2026-12-15 11:00 +01:00"]);
    }

    #[test]
    fn a_new_pattern_for_all_dates_is_the_one_seen_on_the_edited_date() {
        let weekly = at_nine("2026-12-01", every(Frequency::Weekly));
        let daily = at_nine("2026-12-01", every(Frequency::Daily));
        let by_weekday = Recurrence { by_weekday: true, ..every(Frequency::Monthly) };
        let two_months = Recurrence { interval: 2, ..every(Frequency::Monthly) };
        for (event, key, rule, text, dates) in [
            (
                &weekly,
                "2026-12-22",
                every(Frequency::Monthly),
                "Every month on the 22nd",
                ["2026-12-22", "2027-01-22", "2027-02-22"],
            ),
            (
                &weekly,
                "2027-01-05",
                two_months,
                "Every 2 months on the 5th",
                ["2027-01-05", "2027-03-05", "2027-05-05"],
            ),
            (
                &weekly,
                "2027-01-12",
                by_weekday.clone(),
                "Every month on the second Tuesday",
                ["2026-12-08", "2027-01-12", "2027-02-09"],
            ),
            (
                &weekly,
                "2027-03-30",
                by_weekday,
                "Every month on the last Tuesday",
                ["2026-12-29", "2027-01-26", "2027-02-23"],
            ),
            (
                &weekly,
                "2027-01-05",
                every(Frequency::Yearly),
                "Every year on 5 Jan",
                ["2027-01-05", "2028-01-05", "2029-01-05"],
            ),
            (
                &daily,
                "2026-12-24",
                every(Frequency::Weekly),
                "Every week on Thu",
                ["2026-12-03", "2026-12-10", "2026-12-17"],
            ),
        ] {
            let mut edited = appearance(event, day(key)).unwrap();
            edited.repeats = Some(rule);
            let read = |event: &Event| event.repeats.as_ref().unwrap().describe(event.when.first_date());
            assert_eq!(read(&edited), text);
            let out = edit_occurrence(event, day(key), Scope::All, &edited).remove(0);
            assert_eq!((&read(&out)[..], &out.id), (text, &event.id));
            assert_eq!(keys(&out, "2026-01-01", "2030-01-01")[..3], dates);
        }
    }

    #[test]
    fn the_rule_of_an_appearance_reads_right_for_its_date() {
        let fifth = at_nine("2026-12-29", Recurrence { by_weekday: true, ..every(Frequency::Monthly) });
        let shown = appearance(&fifth, day("2027-01-26")).unwrap();
        let rule = shown.repeats.as_ref().unwrap();
        assert_eq!(rule.describe(shown.when.first_date()), "Every month on the last Tuesday");
        let mut rare = shown.clone();
        rare.repeats = Some(Recurrence { interval: 2, ..rule.clone() });
        let out = edit_occurrence(&fifth, day("2027-01-26"), Scope::All, &rare).remove(0);
        assert_eq!(keys(&out, "2026-12-01", "2027-06-01"), ["2026-12-29", "2027-02-23", "2027-04-27"]);
        let same = edit_occurrence(&fifth, day("2027-01-26"), Scope::All, &shown).remove(0);
        assert_eq!(same, fifth);
        let mut fourth = shown.clone();
        fourth.repeats = Some(Recurrence { last: false, ..rule.clone() });
        let out = edit_occurrence(&fifth, day("2027-01-26"), Scope::All, &fourth).remove(0);
        assert_eq!(keys(&out, "2026-12-01", "2027-04-01"), ["2027-01-26", "2027-02-23", "2027-03-23"]);
    }

    #[test]
    fn a_new_rule_for_all_dates_is_counted_from_the_first_one() {
        let mut meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        meeting.changes.insert(day("2026-12-08"), Change::Skip);
        meeting.changes.insert(day("2026-12-15"), Change::Skip);
        let mut edited = appearance(&meeting, day("2026-12-22")).unwrap();
        edited.repeats = Some(Recurrence { interval: 2, ..every(Frequency::Weekly) });
        let out = edit_occurrence(&meeting, day("2026-12-22"), Scope::All, &edited).remove(0);
        assert_eq!(keys(&out, "2026-12-01", "2027-01-30"), ["2026-12-01", "2026-12-29", "2027-01-12", "2027-01-26"]);
        assert_eq!(out.changes.len(), 1);
    }

    #[test]
    fn an_edit_of_an_event_without_a_rule_replaces_it() {
        let single = Event::new("Party", all_day("2026-12-24", "2026-12-24"));
        let edited = Event { title: "Big party".into(), repeats: Some(every(Frequency::Yearly)), ..single.clone() };
        for scope in [Scope::This, Scope::Following, Scope::All] {
            assert_eq!(edit_occurrence(&single, day("2026-12-24"), scope, &edited), std::slice::from_ref(&edited));
            assert_eq!(remove_occurrence(&single, day("2026-12-24"), scope), None);
        }
    }

    #[test]
    fn dates_that_are_not_in_the_series_change_nothing() {
        let mut meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        meeting.changes.insert(day("2026-12-08"), Change::Skip);
        for key in ["2026-12-02", "2026-11-24", "2026-12-08"] {
            assert!(appearance(&meeting, day(key)).is_none());
            for scope in [Scope::This, Scope::Following, Scope::All] {
                assert_eq!(edit_occurrence(&meeting, day(key), scope, &meeting), [meeting.clone()]);
            }
        }
        assert_eq!(remove_occurrence(&meeting, day("2026-12-02"), Scope::This), Some(meeting));
    }

    #[test]
    fn removing_dates_ends_or_empties_the_series() {
        let meeting = at_nine("2026-12-01", times(3, every(Frequency::Weekly)));
        let left = remove_occurrence(&meeting, day("2026-12-08"), Scope::This).unwrap();
        assert_eq!(keys(&left, "2026-01-01", "2030-01-01"), ["2026-12-01", "2026-12-15"]);
        let left = remove_occurrence(&left, day("2026-12-01"), Scope::This).unwrap();
        assert_eq!(remove_occurrence(&left, day("2026-12-15"), Scope::This), None);
        assert_eq!(remove_occurrence(&left, day("2026-12-15"), Scope::Following), None);
        let left = remove_occurrence(&meeting, day("2026-12-15"), Scope::Following).unwrap();
        assert_eq!(keys(&left, "2026-01-01", "2030-01-01"), ["2026-12-01", "2026-12-08"]);
        assert_eq!(remove_occurrence(&meeting, day("2026-12-01"), Scope::Following), None);
        assert_eq!(remove_occurrence(&meeting, day("2026-12-08"), Scope::All), None);
    }

    /// Small and steady numbers, so that a failure can be repeated.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % sides
        }
    }

    fn random_series(dice: &mut Dice) -> Event {
        let kinds = [Frequency::Daily, Frequency::Weekly, Frequency::Monthly, Frequency::Yearly];
        let mut rule = every(kinds[dice.roll(4) as usize]);
        rule.interval = dice.roll(4) as u32;
        rule.by_weekday = dice.roll(2) == 0;
        rule.last = dice.roll(4) == 0;
        for i in 0..dice.roll(4) {
            rule.weekdays.push(Weekday::from_monday_zero_offset(((i * 2 + dice.roll(2)) % 7) as i8).unwrap());
        }
        let first = date(2024, 1, 1).saturating_add(Span::new().days(dice.roll(800) as i64));
        rule.ends = match dice.roll(3) {
            0 => Ends::Never,
            1 => Ends::After { count: dice.roll(12) as u32 },
            _ => Ends::On { date: first.saturating_add(Span::new().days(dice.roll(900) as i64)) },
        };
        let when = When::Time { start: first.at(9, 0, 0, 0), end: first.at(10, 0, 0, 0), zone: BERLIN.into() };
        let mut out = event(when, rule);
        let keys: Vec<Date> = Series::of(&out).dates(Date::MIN, first.saturating_add(Span::new().years(6))).collect();
        for _ in 0..dice.roll(4) {
            out.changes.insert(keys[dice.roll(keys.len().min(12) as u64) as usize], Change::Skip);
        }
        for _ in 0..dice.roll(3) {
            let key = keys[dice.roll(keys.len().min(12) as u64) as usize];
            let when = plain_when(&out, key).unwrap().moved(dice.roll(9) as i64 - 4).unwrap();
            out.set_change(key, when, None, None, None);
        }
        out
    }

    /// Every edit keeps what is before the split, puts the edited appearance
    /// where the person dropped it and keeps the number of appearances.
    #[test]
    fn edits_of_many_random_series_land_where_they_were_dropped() {
        let mut dice = Dice(7);
        let list = |e: &Event| found(e, "2020-01-01", "2033-01-01");
        for round in 0..400 {
            let series = random_series(&mut dice);
            let all = found(&series, "2020-01-01", "2032-01-01");
            let Some(chosen) = all.get(dice.roll(all.len().clamp(1, 15) as u64) as usize) else { continue };
            let (key, days) = (chosen.key, dice.roll(21) as i64 - 10);
            let edited = Event { title: "New".into(), ..moved(&series, &key.to_string(), days) };
            let there = chosen.start.saturating_add(Span::new().days(days));
            let context = || format!("round {round}: {series:?} at {key} by {days}");
            let on = |out: &Event, day: Date| found(out, &day.to_string(), &day.tomorrow().unwrap().to_string());
            let lands = |out: &Event| on(out, there.date()).iter().any(|o| o.start == there && o.title == "New");

            let out = edit_occurrence(&series, key, Scope::Following, &edited);
            let earlier: Vec<Date> = all.iter().map(|o| o.key).filter(|k| *k < key).collect();
            if !earlier.is_empty() {
                assert_eq!(list(&out[0]).iter().map(|o| o.key).collect::<Vec<_>>(), earlier);
                assert!(lands(&out[1]), "{}", context());
                let rule = series.repeats.as_ref().unwrap();
                // From the 29th on, some months are left out.
                let short_months = matches!(rule.every, Frequency::Monthly | Frequency::Yearly)
                    && (plus(key, days).unwrap().day() > 28 || key.day() > 28);
                if rule.ends != Ends::Never && !short_months {
                    let count = |e: &Event| Series::of(e).len();
                    assert_eq!(count(&out[0]) + count(&out[1]), count(&series), "{}", context());
                }
            }
            let out = edit_occurrence(&series, key, Scope::All, &edited).remove(0);
            assert!(lands(&out), "{}", context());
            if days == 0 {
                assert_eq!(out, Event { title: "New".into(), ..series.clone() });
            }

            let mut edited = appearance(&series, key).unwrap();
            let rule = Recurrence { interval: 1, ends: Ends::Never, ..random_series(&mut dice).repeats.unwrap() };
            if rule.same_pattern(edited.repeats.as_ref().unwrap(), key) {
                continue;
            }
            edited.repeats = Some(rule.clone());
            let date = edited.when.first_date();
            let out = edit_occurrence(&series, key, Scope::All, &edited).remove(0);
            assert_eq!(out.repeats.as_ref().unwrap().describe(out.when.first_date()), rule.describe(date));
            assert!(out.when.first_date() >= series.when.first_date().min(date));
            let shown = on(&out, date).iter().any(|o| o.start == chosen.start);
            assert!(shown || !Series::open(date, &rule).contains(date), "{}", context());
        }
    }

    #[test]
    fn an_event_whose_rule_gives_no_date_can_still_be_moved() {
        let stuck = at_nine("2024-11-15", until("2024-11-17", weekly(&[Weekday::Monday])));
        assert_eq!(keys(&stuck, "2024-11-01", "2024-12-31"), ["2024-11-15"]);
        for scope in [Scope::All, Scope::Following] {
            let out = edit_occurrence(&stuck, day("2024-11-15"), scope, &moved(&stuck, "2024-11-15", -6));
            assert_eq!((out.len(), &out[0].repeats), (1, &None));
            assert_eq!(keys(&out[0], "2024-11-01", "2024-12-31"), ["2024-11-09"]);
        }
        let mut longer = moved(&stuck, "2024-11-15", 0);
        longer.repeats = Some(until("2024-11-30", weekly(&[Weekday::Monday])));
        let out = edit_occurrence(&stuck, day("2024-11-15"), Scope::All, &longer);
        assert_eq!(keys(&out[0], "2024-11-01", "2024-12-31"), ["2024-11-18", "2024-11-25"]);
    }

    #[test]
    fn reminders_come_once_and_in_order() {
        let at = |text: &str| text.parse::<Timestamp>().unwrap();
        let mut meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        meeting.reminders = vec![Reminder(10), Reminder(1440), Reminder(10)];
        let mut birthday = event(all_day("2020-12-08", "2020-12-08"), every(Frequency::Yearly));
        birthday.reminders = vec![Reminder(0), Reminder(60 * 24 * 7)];
        let events = [meeting, birthday];
        let due = |from: &str, to: &str| -> Vec<String> {
            reminders(&events, at(from), at(to), &zone(BERLIN)).iter().map(|d| d.at.to_string()).collect()
        };
        assert_eq!(
            due("2026-12-01T07:50:00Z", "2026-12-08T09:00:00Z"),
            ["2026-12-01T08:00:00Z", "2026-12-07T08:00:00Z", "2026-12-08T07:50:00Z", "2026-12-08T08:00:00Z"]
        );
        assert!(due("2026-12-08T08:00:00Z", "2026-12-14T07:59:59Z").is_empty());
        assert!(due("2026-12-08T08:00:00Z", "2026-12-08T08:00:00Z").is_empty());
    }

    #[test]
    fn a_reminder_counts_real_time_across_a_clock_change() {
        let mut early = event(timed("2026-03-28T03:30", "2026-03-28T04:00", BERLIN), every(Frequency::Daily));
        early.reminders = vec![Reminder(120)];
        let due = reminders(
            &[early],
            "2026-03-28T12:00:00Z".parse().unwrap(),
            "2026-03-29T12:00:00Z".parse().unwrap(),
            &zone(NEW_YORK),
        );
        assert_eq!(due.iter().map(|d| d.at.to_string()).collect::<Vec<_>>(), ["2026-03-28T23:30:00Z"]);
    }

    #[test]
    fn a_reminder_follows_a_moved_appearance() {
        let mut meeting = at_nine("2026-12-01", every(Frequency::Weekly));
        meeting.reminders = vec![Reminder(30)];
        let meeting =
            edit_occurrence(&meeting, day("2026-12-08"), Scope::This, &moved(&meeting, "2026-12-08", 3)).remove(0);
        let from = "2026-12-02T00:00:00Z".parse().unwrap();
        let due = reminders(&[meeting], from, "2026-12-14T00:00:00Z".parse().unwrap(), &zone(BERLIN));
        assert_eq!(due.iter().map(|d| d.at.to_string()).collect::<Vec<_>>(), ["2026-12-11T07:30:00Z"]);
    }

    #[test]
    fn the_agenda_lists_whole_days_first() {
        let morning = Event::new("Run", timed("2026-12-24T07:00", "2026-12-24T08:00", BERLIN));
        let night = Event::new("Train", timed("2026-12-23T22:00", "2026-12-24T06:00", BERLIN));
        let week = Event::new("Holidays", all_day("2026-12-20", "2026-12-31"));
        let one = Event::new("Christmas Eve", all_day("2026-12-24", "2026-12-24"));
        let next = Event::new("Lunch", timed("2026-12-25T12:00", "2026-12-25T13:00", BERLIN));
        let list = agenda(&[next, morning, night, one, week], day("2026-12-24"), day("2026-12-26"), &zone(BERLIN));
        let titles: Vec<&str> = list.iter().map(|o| &o.title[..]).collect();
        assert_eq!(titles, ["Holidays", "Christmas Eve", "Train", "Run", "Lunch"]);
    }

    #[test]
    fn a_rule_survives_saving() {
        let rule =
            Recurrence { interval: 2, last: true, by_weekday: true, ..until("2027-01-01", weekly(&[Weekday::Sunday])) };
        let text = serde_json::to_string(&rule).unwrap();
        assert_eq!(serde_json::from_str::<Recurrence>(&text).unwrap(), rule);
        let old = r#"{"every":"monthly","interval":1,"by_weekday":true,"ends":{"kind":"never"}}"#;
        assert!(!serde_json::from_str::<Recurrence>(old).unwrap().last);
    }
}
