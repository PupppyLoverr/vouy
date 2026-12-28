//! Where things go on a calendar. Nothing here draws.

pub use crate::parts::last_day;
use core_model::calendar::Occurrence;
use core_model::time::add_days;
use jiff::SignedDuration;
use jiff::civil::{Date, DateTime};

/// Minutes of a day on the clock. A day with a clock change has as many.
pub const DAY: i32 = 24 * 60;

pub fn minute_of(at: DateTime) -> i32 {
    i32::from(at.hour()) * 60 + i32::from(at.minute())
}

/// Start and end as the clock shows them. When the clock goes back during an
/// event, its end still comes after its start.
pub fn on_the_clock(event: &Occurrence) -> (DateTime, DateTime) {
    let (start, end) = (event.start.datetime(), event.end.datetime());
    let length = event.start.duration_until(&event.end).max(SignedDuration::ZERO);
    if end > start || length.is_zero() { (start, end.max(start)) } else { (start, start.saturating_add(length)) }
}

/// Whole days, and anything as long as a day, lie over the days as a bar. The
/// rest stands between the hours.
pub fn is_bar(event: &Occurrence) -> bool {
    let (start, end) = on_the_clock(event);
    event.all_day || start.duration_until(end) >= SignedDuration::from_hours(24)
}

/// The part of an event that is on one day, and its place among the events it
/// shares its time with. A later one lies over an earlier one, further right.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub event: usize,
    pub from: i32,
    pub to: i32,
    /// False when the event began on an earlier day.
    pub starts: bool,
    pub ends: bool,
    pub column: usize,
    /// How many columns it is wide, with those where a later one lies over it.
    pub span: usize,
    pub columns: usize,
    /// How much of the day one column takes.
    pub step: f32,
}

/// What begins so many minutes later leaves the title of an event free.
const CLEAR: i32 = 30;
/// How far it is moved to the right then.
const NEAR: f32 = 0.3;

impl Piece {
    /// Where it begins and ends across its day, from 0 to 1.
    pub fn across(&self) -> (f32, f32) {
        let end = self.column + self.span;
        (self.column as f32 * self.step, if end == self.columns { 1.0 } else { end as f32 * self.step })
    }
}

/// The pieces of a day in the order they are drawn. An event is drawn at least
/// `least` minutes high, so a short one counts as that long.
pub fn pieces(events: &[Occurrence], day: Date, least: i32) -> Vec<Piece> {
    let mut out: Vec<Piece> = events.iter().enumerate().filter_map(|(i, e)| piece(i, e, day)).collect();
    out.sort_by_key(|p| (p.from, std::cmp::Reverse(p.to), p.event));
    place(&mut out, least);
    out
}

fn piece(index: usize, event: &Occurrence, day: Date) -> Option<Piece> {
    if is_bar(event) {
        return None;
    }
    let (start, end) = on_the_clock(event);
    let (starts, ends) = (start.date() == day, end.date() == day);
    let from = if starts { minute_of(start) } else { 0 };
    let to = if ends { minute_of(end) } else { DAY };
    let runs_in = start.date() < day && (end.date() > day || (ends && to > 0));
    // An event that ends when the day does has no part on the next one.
    let ends = ends || end == add_days(day, 1).at(0, 0, 0, 0);
    let piece = Piece { event: index, from, to, starts, ends, column: 0, span: 1, columns: 1, step: 1.0 };
    (starts || runs_in).then_some(piece)
}

/// The minutes a piece takes up on the screen.
pub fn seen(from: i32, to: i32, least: i32) -> (i32, i32) {
    let to = to.max(from + least).min(DAY);
    (from.min(DAY - least).max(0), to)
}

fn place(pieces: &mut [Piece], least: i32) {
    let area: Vec<(i32, i32)> = pieces.iter().map(|p| seen(p.from, p.to, least)).collect();
    let mut begin = 0;
    while begin < pieces.len() {
        let mut ends: Vec<i32> = Vec::new();
        let (mut stop, mut at) = (area[begin].1, begin);
        while at < pieces.len() && (at == begin || area[at].0 < stop) {
            let (from, to) = area[at];
            let column = ends.iter().position(|end| *end <= from).unwrap_or(ends.len());
            if column == ends.len() {
                ends.push(to);
            } else {
                ends[column] = to;
            }
            pieces[at].column = column;
            stop = stop.max(to);
            at += 1;
        }
        let mut step = (1.0 / ends.len() as f32).min(NEAR);
        for i in begin..at {
            let meets = |other: &usize| area[*other].0 < area[i].1 && area[i].0 < area[*other].1;
            let right = |other: &usize| pieces[*other].column > pieces[i].column && meets(other);
            // It must not lie over what began before it.
            let limit = (begin..i).filter(right).map(|o| pieces[o].column).min().unwrap_or(ends.len());
            if (i + 1..at).any(|o| meets(&o) && area[o].0 < area[i].0 + CLEAR) {
                step = 1.0 / ends.len() as f32;
            }
            pieces[i].span = limit - pieces[i].column;
            pieces[i].columns = ends.len();
        }
        pieces[begin..at].iter_mut().filter(|p| p.columns > 1).for_each(|p| p.step = step);
        begin = at;
    }
}

/// A line over one or more days of a row of days.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub item: usize,
    /// The first and the last day, counted from the start of the row.
    pub from: usize,
    pub to: usize,
    /// False when it goes on to the left or to the right of the row.
    pub starts: bool,
    pub ends: bool,
    pub lane: usize,
}

/// Puts things that last from one date to another on lines, without two on the
/// same place. Those of one day keep their order below the longer ones.
pub fn lanes(items: &[(Date, Date)], first: Date, days: usize) -> Vec<Strip> {
    let last = add_days(first, days as i64 - 1);
    let index = |date: Date| (first.duration_until(date).as_hours() / 24).clamp(0, days as i64 - 1) as usize;
    let mut out: Vec<Strip> = items
        .iter()
        .enumerate()
        .filter(|(_, (from, to))| *from <= last && *to >= first)
        .map(|(item, (from, to))| Strip {
            item,
            from: index(*from),
            to: index(*to),
            starts: *from >= first,
            ends: *to <= last,
            lane: 0,
        })
        .collect();
    out.sort_by_key(|s| (s.from, std::cmp::Reverse(s.to), s.item));
    let mut taken: Vec<Vec<bool>> = Vec::new();
    for strip in &mut out {
        let free = |lane: &Vec<bool>| !lane[strip.from..=strip.to].contains(&true);
        strip.lane = taken.iter().position(free).unwrap_or(taken.len());
        if strip.lane == taken.len() {
            taken.push(vec![false; days]);
        }
        taken[strip.lane][strip.from..=strip.to].fill(true);
    }
    out
}

/// Which lines have room when there are `rows` of them, and how many things
/// each day leaves out. A day that leaves something out keeps its last row free
/// to say so.
pub fn fit(strips: &[Strip], days: usize, rows: usize) -> (Vec<bool>, Vec<usize>) {
    let mut full = vec![false; days];
    for strip in strips.iter().filter(|s| s.lane >= rows) {
        full[strip.from..=strip.to].fill(true);
    }
    let shown = |s: &Strip| match (s.lane + 1).cmp(&rows) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Equal => !full[s.from..=s.to].contains(&true),
        std::cmp::Ordering::Greater => false,
    };
    let shown: Vec<bool> = strips.iter().map(shown).collect();
    let mut left = vec![0; days];
    for (strip, _) in strips.iter().zip(&shown).filter(|(_, shown)| !**shown) {
        left[strip.from..=strip.to].iter_mut().for_each(|n| *n += 1);
    }
    (shown, left)
}

/// "14 to 20 December", with the year when it is not the present one.
pub fn range_title(first: Date, last: Date, today: Date, short: bool) -> String {
    let month = if short { "%-d %b" } else { "%-d %B" };
    let end = if last.year() == today.year() { month.to_string() } else { format!("{month} %Y") };
    if first == last {
        let day = if short { "%a" } else { "%A" };
        return first.strftime(&format!("{day} {end}")).to_string();
    }
    let start = match () {
        _ if first.year() != last.year() => format!("{month} %Y"),
        _ if first.month() != last.month() => month.to_string(),
        _ => "%-d".to_string(),
    };
    format!("{} to {}", first.strftime(&start), last.strftime(&end))
}

pub fn month_title(date: Date, short: bool) -> String {
    date.strftime(if short { "%b %Y" } else { "%B %Y" }).to_string()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use core_model::calendar::{Event, When, occurrences};
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    /// One appearance, as a calendar in `view` gets it.
    pub fn shown(start: &str, end: &str, zone: &str, view: &str) -> Occurrence {
        let when = When::Time { start: start.parse().unwrap(), end: end.parse().unwrap(), zone: zone.into() };
        let around = when.first_date();
        let list = occurrences(
            &Event::new("Event", when),
            add_days(around, -3),
            add_days(around, 9),
            &TimeZone::get(view).unwrap(),
        );
        list.into_iter().next().unwrap()
    }

    fn utc(start: &str, end: &str) -> Occurrence {
        shown(start, end, "UTC", "UTC")
    }

    fn whole(first: Date, last: Date, view: &str) -> Occurrence {
        let event = Event::new("Days", When::Day { first, last });
        let list = occurrences(&event, add_days(first, -2), add_days(last, 3), &TimeZone::get(view).unwrap());
        list.into_iter().next().unwrap()
    }

    fn places(events: &[Occurrence], day: Date) -> Vec<(usize, usize, usize, usize)> {
        pieces(events, day, 22).iter().map(|p| (p.event, p.column, p.span, p.columns)).collect()
    }

    #[test]
    fn a_later_event_is_moved_as_far_as_the_words_under_it_need() {
        let day = date(2026, 12, 24);
        let across = |second: &str| {
            let list = [utc("2026-12-24T09:00", "2026-12-24T12:00"), utc(second, "2026-12-24T11:00")];
            pieces(&list, day, 22).iter().map(Piece::across).collect::<Vec<_>>()
        };
        assert_eq!(across("2026-12-24T09:15"), [(0.0, 1.0), (0.5, 1.0)]);
        assert_eq!(across("2026-12-24T09:30"), [(0.0, 1.0), (NEAR, 1.0)]);
    }

    #[test]
    fn later_events_lie_over_earlier_ones() {
        let day = date(2026, 12, 24);
        let list = [
            utc("2026-12-24T09:00", "2026-12-24T12:00"),
            utc("2026-12-24T09:30", "2026-12-24T10:00"),
            utc("2026-12-24T10:00", "2026-12-24T11:00"),
            utc("2026-12-24T10:15", "2026-12-24T10:45"),
            utc("2026-12-24T11:30", "2026-12-24T12:30"),
            utc("2026-12-24T12:30", "2026-12-24T13:00"),
        ];
        assert_eq!(
            places(&list, day),
            [(0, 0, 3, 3), (1, 1, 2, 3), (2, 1, 2, 3), (3, 2, 1, 3), (4, 1, 2, 3), (5, 0, 1, 1)]
        );
    }

    #[test]
    fn no_event_lies_over_the_left_of_an_earlier_one() {
        let day = date(2026, 12, 24);
        let list: Vec<Occurrence> = (0..160)
            .map(|i| {
                let from = (i * 37) % 1380;
                let to = (from + (i * 53) % 190).min(1439);
                let clock = |m: i32| format!("2026-12-24T{:02}:{:02}", m / 60, m % 60);
                utc(&clock(from), &clock(to))
            })
            .collect();
        let placed = pieces(&list, day, 22);
        assert_eq!(placed.len(), list.len());
        for (i, a) in placed.iter().enumerate() {
            assert!(a.span >= 1 && a.column + a.span <= a.columns);
            for b in &placed[i + 1..] {
                let ((a0, a1), (b0, b1)) = (seen(a.from, a.to, 22), seen(b.from, b.to, 22));
                let beside = a.column < b.column || b.column + b.span <= a.column;
                let apart = a1 <= b0 || b1 <= a0 || beside;
                assert!(apart, "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn very_short_events_count_as_high_as_they_are_drawn() {
        let day = date(2026, 12, 24);
        let list = [
            utc("2026-12-24T09:00", "2026-12-24T09:00"),
            utc("2026-12-24T09:05", "2026-12-24T09:10"),
            utc("2026-12-24T09:25", "2026-12-24T09:30"),
            utc("2026-12-24T23:59", "2026-12-24T23:59"),
        ];
        assert_eq!(places(&list, day), [(0, 0, 2, 2), (1, 1, 1, 2), (2, 0, 1, 2), (3, 0, 1, 1)]);
        assert_eq!(seen(1439, 1439, 22), (1418, 1440));
    }

    #[test]
    fn an_event_over_midnight_is_on_both_days() {
        let night = [utc("2026-12-24T23:00", "2026-12-25T01:30")];
        let (first, second) = (pieces(&night, date(2026, 12, 24), 22), pieces(&night, date(2026, 12, 25), 22));
        assert_eq!((first[0].from, first[0].to, first[0].starts, first[0].ends), (1380, 1440, true, false));
        assert_eq!((second[0].from, second[0].to, second[0].starts, second[0].ends), (0, 90, false, true));
        assert!(pieces(&night, date(2026, 12, 26), 22).is_empty());
        let until = [utc("2026-12-24T22:00", "2026-12-25T00:00")];
        assert!(pieces(&until, date(2026, 12, 24), 22)[0].ends);
        assert!(pieces(&until, date(2026, 12, 25), 22).is_empty());
        assert_eq!(last_day(&until[0]), date(2026, 12, 24));
        let nothing = [utc("2026-12-25T00:00", "2026-12-25T00:00")];
        assert_eq!(pieces(&nothing, date(2026, 12, 25), 22).len(), 1);
        assert_eq!(last_day(&nothing[0]), date(2026, 12, 25));
    }

    #[test]
    fn a_clock_change_does_not_move_an_event_from_its_hours() {
        let ny = "America/New_York";
        let hours = |start: &str, end: &str, day: Date| {
            let piece = pieces(&[shown(start, end, ny, ny)], day, 22).remove(0);
            (piece.from, piece.to)
        };
        let (forward, back) = (date(2026, 3, 8), date(2026, 11, 1));
        assert_eq!(hours("2026-03-08T09:00", "2026-03-08T10:00", forward), (540, 600));
        assert_eq!(hours("2026-03-08T01:30", "2026-03-08T03:30", forward), (90, 210));
        assert_eq!(hours("2026-11-01T09:00", "2026-11-01T10:00", back), (540, 600));
        assert_eq!(hours("2026-11-01T00:30", "2026-11-01T04:00", back), (30, 240));
        // 01:45 before the clock goes back until 01:15 after it.
        let around = shown("2026-11-01T05:45", "2026-11-01T06:15", "UTC", ny);
        let piece = &pieces(&[around], back, 22)[0];
        assert_eq!((piece.from, piece.to), (105, 135));
    }

    #[test]
    fn long_events_are_bars_and_end_on_the_right_day() {
        let day = date(2026, 12, 24);
        let trip = whole(day, date(2026, 12, 27), "Europe/Berlin");
        assert!(is_bar(&trip) && last_day(&trip) == date(2026, 12, 27));
        assert!(is_bar(&utc("2026-12-24T09:00", "2026-12-25T09:00")));
        assert!(!is_bar(&utc("2026-12-24T09:00", "2026-12-25T08:59")));
        // The day begins at 01:00 where the clock goes forward at midnight.
        let short = whole(date(2026, 9, 5), date(2026, 9, 5), "America/Santiago");
        assert_eq!((short.start.date(), last_day(&short)), (date(2026, 9, 5), date(2026, 9, 5)));
    }

    #[test]
    fn bars_go_on_from_week_to_week() {
        let monday = date(2026, 12, 21);
        let items = [
            (date(2026, 12, 23), date(2026, 12, 29)),
            (date(2026, 12, 21), date(2026, 12, 21)),
            (date(2026, 12, 21), date(2026, 12, 23)),
            (date(2026, 12, 24), date(2026, 12, 24)),
        ];
        let week = lanes(&items, monday, 7);
        let short: Vec<_> = week.iter().map(|s| (s.item, s.from, s.to, s.starts, s.ends, s.lane)).collect();
        assert_eq!(
            short,
            [(2, 0, 2, true, true, 0), (1, 0, 0, true, true, 1), (0, 2, 6, true, false, 1), (3, 3, 3, true, true, 0)]
        );
        let next = lanes(&items, date(2026, 12, 28), 7);
        assert_eq!((next.len(), next[0].from, next[0].to, next[0].starts, next[0].ends), (1, 0, 1, false, true));
    }

    #[test]
    fn a_day_with_too_much_says_how_much_it_leaves_out() {
        let monday = date(2026, 12, 21);
        let tuesday = date(2026, 12, 22);
        let mut items = vec![(monday, tuesday); 3];
        items.extend([(monday, monday); 2]);
        let week = lanes(&items, monday, 7);
        let (shown, left) = fit(&week, 7, 5);
        assert_eq!((shown, left[0], left[1]), (vec![true; 5], 0, 0));
        let (shown, left) = fit(&week, 7, 3);
        assert_eq!((shown, left[0], left[1]), (vec![true, true, false, false, false], 3, 1));
        let (shown, left) = fit(&week, 7, 1);
        assert_eq!((shown, left[0], left[1]), (vec![false; 5], 5, 3));
        assert_eq!(fit(&week, 7, 0).1[0], 5);
    }

    #[test]
    fn titles_name_the_period() {
        let today = date(2026, 12, 24);
        let title = |a: Date, b: Date, short: bool| range_title(a, b, today, short);
        assert_eq!(title(date(2026, 12, 14), date(2026, 12, 20), false), "14 to 20 December");
        assert_eq!(title(date(2026, 11, 30), date(2026, 12, 6), false), "30 November to 6 December");
        assert_eq!(title(date(2026, 12, 28), date(2027, 1, 3), false), "28 December 2026 to 3 January 2027");
        assert_eq!(title(date(2027, 2, 1), date(2027, 2, 7), true), "1 to 7 Feb 2027");
        assert_eq!(title(today, today, false), "Thursday 24 December");
        assert_eq!(title(today, today, true), "Thu 24 Dec");
        assert_eq!((month_title(today, false), month_title(today, true)), ("December 2026".into(), "Dec 2026".into()));
    }
}
