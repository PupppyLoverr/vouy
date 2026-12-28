//! The chart that suits a table.
//!
//! Every figure comes from the table as it stands. The one that can be added up is the part called Others, and only where
//! adding makes sense. A heading that nobody gave says what the numbers show, never why.

use crate::table::{Column, Kind, Table, short};
use serde::{Deserialize, Serialize};
use vv_core::papers::{Chart, ChartForm, Series};

/// Names beside each other before the small ones are gathered.
const MOST_NAMES: usize = 7;
/// Names that a chart can still choose the largest from without asking.
const MOST_WITHOUT_ASKING: usize = 24;
const MOST_POINTS: usize = 2000;
const MOST_SERIES: usize = 4;
const MOST_PARTS: usize = 5;

/// What is asked for. Whatever is left out follows from the table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ask {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<ChartForm>,
    /// The column with the names or dates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<String>,
    /// The columns with the figures.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    /// The names of the rows to show.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<String>,
    /// Shows this many of the largest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suited {
    pub chart: Chart,
    /// What is counted.
    pub subtitle: String,
    /// The place of each row in time, in days, when the steps are uneven.
    pub at: Vec<f64>,
    /// Why it has this form.
    pub reason: String,
    pub notes: Vec<String>,
}

struct Line {
    label: String,
    text: String,
    day: Option<f64>,
    values: Vec<f64>,
}

fn list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [a] => a.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn quoted<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names.map(|n| format!("'{}'", short(n))).collect::<Vec<_>>().join(", ")
}

/// Whether figures can be added up. A mean, a speed or a price cannot.
fn adds_up(c: &Column, values: &[f64]) -> bool {
    if values.iter().any(|v| *v < 0.0) {
        return false;
    }
    if c.kind == Kind::Percent {
        return (values.iter().sum::<f64>() - 100.0).abs() <= 1.0;
    }
    let unit = c.unit.to_lowercase();
    if unit.contains('/') || unit.contains('°') || matches!(unit.as_str(), "fps" | "hz" | "khz" | "db" | "mph" | "ppm" | "bpm" | "c" | "f" | "x" | "v" | "a") {
        return false;
    }
    let name = c.name.to_lowercase();
    let held = ["average", "mean", "median", "rate", "score", "price", "index", "speed", "temperature", "age", "ratio", "share", "per", "rating", "density", "rank", "growth", "change", "year", "height"];
    !name.split(|c: char| !c.is_alphabetic()).any(|w| held.contains(&w))
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Year, month and day of a number of days since 1970.
fn civil(days: f64) -> (i64, usize, i64) {
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m as usize, doy - (153 * mp + 2) / 5 + 1)
}

/// Dates written in figures become names of months. Returns the year when all lie in one, to be told once.
fn date_names(lines: &mut [Line]) -> Option<i64> {
    if lines.iter().any(|l| l.text.chars().any(char::is_alphabetic) || l.text.len() <= 4) {
        return None;
    }
    let all: Vec<(i64, usize, i64)> = lines.iter().filter_map(|l| l.day).map(civil).collect();
    let one = all.windows(2).all(|w| w[0].0 == w[1].0);
    let months = all.iter().all(|d| d.2 == 1) && all.windows(2).all(|w| w[0] != w[1]);
    for (l, (y, m, d)) in lines.iter_mut().zip(all.iter().copied()) {
        let month = MONTHS[m - 1];
        let day = if months { month.to_string() } else { format!("{d} {month}") };
        l.label = if one { day } else { format!("{day} {y}") };
    }
    one.then(|| all.first().map(|d| d.0)).flatten()
}

fn is_total(s: &str) -> bool {
    matches!(s.trim().trim_end_matches(':').to_lowercase().as_str(), "total" | "totals" | "sum" | "all" | "grand total" | "overall" | "summe" | "gesamt" | "somme" | "totaal")
}

/// Chooses form, rows and columns for a table.
pub fn suit(t: &Table, ask: &Ask) -> Result<Suited, String> {
    let names = || quoted(t.columns.iter().map(|c| c.name.as_str()));
    let find = |n: &String| t.column(n).ok_or_else(|| format!("The table has no column '{}'. It has {}.", short(n), names()));
    let figures = |i: usize| matches!(t.columns[i].kind, Kind::Number | Kind::Percent);
    let mut notes = vec![];
    let label = match &ask.labels {
        Some(n) => Some(find(n)?),
        None => (0..t.columns.len()).find(|i| t.columns[*i].kind == Kind::Date).or_else(|| (0..t.columns.len()).find(|i| t.columns[*i].kind == Kind::Text && !ask.columns.contains(&t.columns[*i].name))),
    };
    if let Some(q) = t.question.as_ref().filter(|_| label.is_some_and(|i| t.is_unclear(i))) {
        return Err(q.clone());
    }
    let columns: Vec<usize> = if ask.columns.is_empty() {
        let all: Vec<usize> = (0..t.columns.len()).filter(|i| Some(*i) != label && figures(*i)).collect();
        let first = *all.first().ok_or_else(|| format!("The table has no column with numbers. It has {}.", names()))?;
        let most = |i: usize| t.rows.iter().filter_map(|r| r.cells[i].value).fold(0.0, |a: f64, v| a.max(v.abs()));
        // One scale can only hold what is measured the same way.
        let near = |i: usize| t.columns[i].unit == t.columns[first].unit && t.columns[i].kind == t.columns[first].kind && (0.05..=20.0).contains(&(most(i) / most(first).max(1e-12)));
        let (mut same, other): (Vec<usize>, Vec<usize>) = all.into_iter().partition(|i| near(*i));
        if same.len() > MOST_SERIES {
            return Err(format!("The table has {} columns that could be shown: {}. A chart holds up to {MOST_SERIES}. Say which with columns.", same.len(), quoted(same.iter().map(|i| t.columns[*i].name.as_str()))));
        }
        if ask.form == Some(ChartForm::Ring) {
            same.truncate(1);
        }
        if !other.is_empty() {
            notes.push(format!("Not shown, because they need a scale of their own: {}.", quoted(other.iter().map(|i| t.columns[*i].name.as_str()))));
        }
        same
    } else {
        let list = ask.columns.iter().map(find).collect::<Result<Vec<_>, _>>()?;
        if let Some(i) = list.iter().find(|i| !figures(**i)) {
            return Err(format!("'{}' holds no numbers.", short(&t.columns[*i].name)));
        }
        if list.len() > MOST_SERIES {
            return Err(format!("A chart holds up to {MOST_SERIES} columns. Make several charts."));
        }
        if let Some(i) = list.iter().find(|i| t.columns[**i].unit != t.columns[list[0]].unit) {
            let unit = |i: usize| if t.columns[i].unit.is_empty() { "no unit".to_string() } else { t.columns[i].unit.clone() };
            return Err(format!("'{}' is in {} and '{}' in {}. One scale cannot hold both. Make two charts.", short(&t.columns[list[0]].name), unit(list[0]), short(&t.columns[*i].name), unit(*i)));
        }
        list
    };
    if let Some(q) = t.question.as_ref().filter(|_| columns.iter().any(|i| t.is_unclear(*i))) {
        return Err(q.clone());
    }
    let main = &t.columns[columns[0]];
    let dated = label.is_some_and(|i| t.columns[i].kind == Kind::Date);
    let mut lines: Vec<Line> = vec![];
    for r in &t.rows {
        // A figure that is missing or could not be read has been told by the reader.
        let Some(values) = columns.iter().map(|i| r.cells[*i].value).collect::<Option<Vec<f64>>>() else { continue };
        let cell = label.map(|i| &r.cells[i]);
        if dated && cell.is_none_or(|c| c.value.is_none()) {
            continue;
        }
        let text = cell.map(|c| c.text.clone()).unwrap_or_default();
        if text.is_empty() && label.is_some() {
            notes.push(format!("Row {} has no name. It is left out.", r.number));
            continue;
        }
        lines.push(Line { label: text.clone(), text, day: cell.and_then(|c| c.value).filter(|_| dated), values });
    }
    if label.is_none() && lines.len() > 1 {
        return Err("The table has numbers and no names for them. Add a column with names or dates.".into());
    }
    // A sum under the column would count everything twice.
    if lines.len() > 2 && lines.last().is_some_and(|l| is_total(&l.text)) {
        let last = lines.pop().map(|l| l.text).unwrap_or_default();
        notes.push(format!("The row '{}' is the sum of the others. It is not shown as a part.", short(&last)));
    }
    if !ask.rows.is_empty() {
        let is = |l: &Line, n: &String| l.text.eq_ignore_ascii_case(n.trim());
        if let Some(n) = ask.rows.iter().find(|n| !lines.iter().any(|l| is(l, n))) {
            return Err(format!("The table has no row '{}' with figures. It begins with {}.", short(n), quoted(lines.iter().take(8).map(|l| l.text.as_str()))));
        }
        lines.retain(|l| ask.rows.iter().any(|n| is(l, n)));
    }
    if lines.is_empty() {
        return Err("No row of the table has a figure that can be shown.".into());
    }
    if let Some(n) = lines.iter().enumerate().find(|(i, l)| lines[..*i].iter().any(|o| if dated { o.day == l.day } else { o.label == l.label })) {
        return Err(format!("'{}' stands in several rows. Give one row for each {}, or choose rows that differ.", short(&n.1.text), if dated { "date" } else { "name" }));
    }
    let mut year = None;
    let mut at = vec![];
    if dated {
        if lines.windows(2).any(|w| w[0].day > w[1].day) {
            lines.sort_by(|a, b| a.day.unwrap_or(0.0).total_cmp(&b.day.unwrap_or(0.0)));
            notes.push("The rows are put in the order of time.".into());
        }
        let days: Vec<f64> = lines.iter().filter_map(|l| l.day).collect();
        let steps: Vec<f64> = days.windows(2).map(|w| w[1] - w[0]).collect();
        let (least, most) = (steps.iter().copied().fold(f64::MAX, f64::min), steps.iter().copied().fold(0.0, f64::max));
        if most > least * 1.35 {
            // The line is dashed where a stretch of time is missing.
            at = days.iter().map(|d| d - days[0]).collect();
        }
        year = date_names(&mut lines);
    }
    let first: Vec<f64> = lines.iter().map(|l| l.values[0]).collect();
    let sum: f64 = first.iter().sum();
    let whole = main.kind == Kind::Percent && (sum - 100.0).abs() <= 1.0 && first.iter().all(|v| *v >= 0.0);
    let one = columns.len() == 1;
    let (form, reason) = match ask.form {
        Some(ChartForm::Line) if !dated => return Err("A line joins moments in time, and these rows are names. Use bars.".into()),
        Some(ChartForm::Ring) if !one => return Err("A ring shows the parts of one whole. Choose one column.".into()),
        Some(ChartForm::Ring) if first.iter().any(|v| *v < 0.0) => return Err("A ring cannot show figures below zero. Use bars.".into()),
        Some(ChartForm::Ring) if sum <= 0.0 => return Err("All parts are zero, so there is no ring to draw.".into()),
        Some(ChartForm::Ring) if main.kind == Kind::Percent && !whole => return Err(format!("The parts add up to {}% and not to 100%, so a ring would be wrong. Use bars.", (sum * 10.0).round() / 10.0)),
        Some(ChartForm::Ring) if !adds_up(main, &first) => return Err(format!("'{}' cannot be added up to a whole, so a ring would be wrong. Use bars.", short(&main.name))),
        Some(f) => (f, "As asked."),
        None if dated && lines.len() > 3 => (ChartForm::Line, "The rows are moments in time, so a line shows the course."),
        None if dated => (ChartForm::Bars, "Only a few moments in time, so bars compare them."),
        None if one && whole && (2..=MOST_PARTS).contains(&lines.len()) => (ChartForm::Ring, "A few parts that add up to 100%."),
        None => (ChartForm::Bars, "The rows are names, so bars compare them."),
    };
    if !dated {
        let most = if form == ChartForm::Ring { MOST_PARTS } else { MOST_NAMES };
        if ask.rows.is_empty() && ask.top.is_none() && lines.len() > MOST_WITHOUT_ASKING {
            return Err(format!("The table has {} rows without dates. Say which ones matter with rows, or give top for the largest.", lines.len()));
        }
        // Names that were asked for one by one all stay.
        let most = if ask.rows.is_empty() { ask.top.map(|n| n.clamp(1, 20)).or(Some(most).filter(|m| lines.len() > *m).map(|m| m - 1)) } else { None };
        if let Some(keep) = most.filter(|k| *k < lines.len()) {
            lines.sort_by(|a, b| b.values[0].total_cmp(&a.values[0]));
            let rest = lines.split_off(keep);
            let all_add = columns.iter().enumerate().all(|(k, i)| adds_up(&t.columns[*i], &lines.iter().chain(&rest).map(|l| l.values[k]).collect::<Vec<_>>()));
            if all_add {
                let values = (0..columns.len()).map(|k| rest.iter().map(|l| l.values[k]).sum()).collect();
                notes.push(format!("The largest {keep} are shown. The other {} are added up as Others.", rest.len()));
                lines.push(Line { label: format!("Others ({})", rest.len()), text: String::new(), day: None, values });
            } else if form == ChartForm::Ring {
                return Err("The small parts cannot be added up. Use bars.".into());
            } else {
                notes.push(format!("The largest {keep} of {} are shown. The others cannot be added up, so they are left out.", keep + rest.len()));
            }
        }
    }
    if lines.len() > MOST_POINTS {
        return Err(format!("The table has {} rows. A chart shows up to {MOST_POINTS}. Give one row for each week or month.", lines.len()));
    }
    if dated && form == ChartForm::Bars && lines.len() > MOST_WITHOUT_ASKING {
        return Err(format!("{} bars are too many to read. Use a line.", lines.len()));
    }
    if form == ChartForm::Bars && !at.is_empty() {
        notes.push("The dates are not evenly spaced, and bars do not show that. A line would.".into());
        at.clear();
    }
    let highest = {
        let named: Vec<usize> = (0..lines.len()).filter(|i| !lines[*i].text.is_empty()).collect();
        let top = named.iter().copied().max_by(|a, b| lines[*a].values[0].total_cmp(&lines[*b].values[0]));
        top.filter(|i| one && lines.len() > 1 && lines[*i].values[0] > 0.0 && named.iter().filter(|o| lines[**o].values[0] == lines[*i].values[0]).count() == 1)
    };
    let mut highlight = match &ask.highlight {
        Some(h) => {
            let h = h.trim();
            Some(lines.iter().position(|l| l.text.eq_ignore_ascii_case(h) || l.label.eq_ignore_ascii_case(h)).ok_or_else(|| format!("The chart has no '{}' to set apart. It has {}.", short(h), quoted(lines.iter().take(12).map(|l| l.label.as_str()))))?)
        }
        None => None,
    };
    let columns_named = list(&columns.iter().map(|i| t.columns[*i].name.as_str()).collect::<Vec<_>>());
    let title = match (&ask.title, highest) {
        (Some(t), _) => t.trim().to_string(),
        (None, Some(i)) if ask.highlight.is_none() => {
            highlight = Some(i);
            let name = &lines[i].label;
            match form {
                ChartForm::Ring => format!("Largest part: {name}"),
                ChartForm::Line => match year.filter(|_| !dated) {
                    Some(y) => format!("Highest in {name} {y}"),
                    None => format!("Highest in {name}"),
                },
                ChartForm::Bars if dated => format!("Highest in {name}"),
                ChartForm::Bars => format!("Highest: {name}"),
            }
        }
        _ => columns_named.clone(),
    };
    if ask.title.is_none() && ask.subtitle.is_none() && columns.iter().all(|i| t.columns[*i].name.len() == 4 && t.columns[*i].name.parse::<u32>().is_ok()) {
        notes.push("The columns are named by years, so the chart does not say what it counts. Say it with title or subtitle.".into());
    }
    let mut subtitle = match &ask.subtitle {
        Some(s) => s.trim().to_string(),
        None if title == columns_named => String::new(),
        None => columns_named,
    };
    if let (Some(y), None) = (year, &ask.subtitle) {
        subtitle = if subtitle.is_empty() { y.to_string() } else { format!("{subtitle}, {y}") };
    }
    let source = match &ask.source {
        Some(s) => s.trim().to_string(),
        None => {
            if t.name.is_empty() {
                notes.push("No source is given. Say where the figures come from with source.".into());
            }
            t.name.clone()
        }
    };
    let series = columns.iter().enumerate().map(|(k, i)| Series { name: t.columns[*i].name.clone(), values: lines.iter().map(|l| l.values[k]).collect() }).collect();
    let chart = Chart { form, title, labels: lines.into_iter().map(|l| l.label).collect(), series, unit: main.unit.clone(), highlight, source, at: at.clone() };
    Ok(Suited { chart, subtitle, at, reason: reason.into(), notes })
}

/// A title of the library that shows a chart: its id, its fields and how long it should stand, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub asset: &'static str,
    pub fields: Vec<(String, String)>,
    pub seconds: f64,
}

/// A chart from a card. One number alone is written large.
pub fn drawn(c: &Chart) -> Drawn {
    let subtitle = match &c.series[..] {
        [s] if s.name != c.title => s.name.clone(),
        _ => String::new(),
    };
    title(&Suited { chart: c.clone(), subtitle, ..Default::default() })
}

fn write(v: f64) -> String {
    // Sums of decimals such as 0.1 and 0.2 end in noise.
    let r = (v * 1e9).round() / 1e9;
    if v.abs() < 1e6 { r.to_string() } else { v.to_string() }
}

pub fn title(s: &Suited) -> Drawn {
    let c = &s.chart;
    let field = |k: &str, v: String| (k.to_string(), v);
    let one_line = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    if let ([label], [only]) = (&c.labels[..], &c.series[..])
        && let [v] = only.values[..]
    {
        let unit = c.unit.trim();
        let (before, after) = match unit.chars().next().filter(|c| "$€£¥₹₩₺₽₿".contains(*c)) {
            Some(m) => (m.to_string(), unit[m.len_utf8()..].to_string()),
            None if unit.is_empty() || unit.starts_with(['%', '°']) => (String::new(), unit.into()),
            None => (String::new(), format!(" {unit}")),
        };
        let what = if s.subtitle.is_empty() { &c.title } else { &s.subtitle };
        let words = [what.as_str(), label.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
        return Drawn { asset: "title/stat-number", fields: vec![field("value", write(v)), field("prefix", before), field("suffix", after), field("label", one_line(&words))], seconds: 5.0 };
    }
    // A bar in the name of a series would be read as the end of it.
    let mut data = format!("names: {}", c.series.iter().map(|s| one_line(&s.name).replace('|', "/")).collect::<Vec<_>>().join(" | "));
    if !s.at.is_empty() {
        data += &format!("\nat: {}", s.at.iter().map(f64::to_string).collect::<Vec<_>>().join(" "));
    }
    for (i, l) in c.labels.iter().enumerate() {
        data += &format!("\n{} | {}", one_line(l), c.series.iter().map(|s| write(s.values.get(i).copied().unwrap_or(0.0))).collect::<Vec<_>>().join(" | "));
    }
    let form = match c.form {
        ChartForm::Bars => "bars",
        ChartForm::Line => "line",
        ChartForm::Ring => "ring",
    };
    let source = c.source.trim();
    let fields = vec![
        field("title", one_line(&c.title)),
        field("subtitle", one_line(&s.subtitle)),
        field("data", data),
        field("form", form.into()),
        field("unit", c.unit.clone()),
        field("highlight", c.highlight.and_then(|i| c.labels.get(i)).map(|l| one_line(l)).unwrap_or_default()),
        field("source", if source.is_empty() || source.to_lowercase().starts_with("source") { source.into() } else { format!("Source: {source}") }),
    ];
    let seconds = 5.5 + 0.3 * (c.labels.len() * c.series.len()).min(20) as f64;
    Drawn { asset: "title/chart", fields, seconds }
}

/// What differs between the rows a chart shows and the rows that the table would give now.
pub fn differences(shown: &str, now: &str) -> Vec<String> {
    let rows = |t: &str| -> Vec<(String, String)> { t.lines().skip(1).filter(|l| !l.starts_with("at:")).filter_map(|l| l.split_once(" | ").map(|(a, b)| (a.to_string(), b.to_string()))).collect() };
    let (a, b) = (rows(shown), rows(now));
    let mut out: Vec<String> = vec![];
    for (k, v) in &a {
        match b.iter().find(|x| x.0 == *k) {
            Some((_, w)) if w != v => out.push(format!("'{}': the film shows {v}, the file says {w}.", short(k))),
            None => out.push(format!("'{}' is in the film and not in the file any more.", short(k))),
            _ => {}
        }
    }
    out.extend(b.iter().filter(|(k, _)| !a.iter().any(|x| x.0 == *k)).map(|(k, v)| format!("'{}', {v}, is new in the file.", short(k))));
    if out.is_empty() && shown.lines().next() != now.lines().next() {
        out.push("The names of the columns differ.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::{Hints, from_text};

    fn suits(text: &str, ask: Ask) -> Result<Suited, String> {
        suit(&from_text("visitors.csv", text, Hints::default()).unwrap(), &ask)
    }

    fn plain(text: &str) -> Suited {
        suits(text, Ask::default()).unwrap()
    }

    #[test]
    fn the_table_decides_the_form() {
        let s = plain("Season,Visitors\nWinter,18\nSpring,34\nSummer,62\nAutumn,41");
        assert_eq!((s.chart.form, s.chart.title.as_str(), s.chart.highlight, s.subtitle.as_str(), s.chart.source.as_str()), (ChartForm::Bars, "Highest: Summer", Some(2), "Visitors", "visitors.csv"));
        assert_eq!(s.chart.series[0].values, [18.0, 34.0, 62.0, 41.0]);
        let s = plain("Part,Share\nRent,45%\nFood,30%\nOther,25%");
        assert_eq!((s.chart.form, s.chart.unit.as_str(), s.chart.title.as_str()), (ChartForm::Ring, "%", "Largest part: Rent"));
        // Shares that do not add up are no ring.
        assert_eq!(plain("Part,Share\nRent,45%\nFood,30%").chart.form, ChartForm::Bars);
        let s = plain("Year,Boats,Cars\n2020,1,2\n2021,3,4\n2022,5,6\n2023,7,9");
        assert_eq!((s.chart.form, s.chart.series.len(), s.chart.title.as_str(), s.chart.highlight), (ChartForm::Line, 2, "Boats and Cars", None));
        assert!(plain("Month,2023,2024\nJan,1,2\nFeb,3,4").notes.iter().any(|n| n.contains("does not say what it counts")));
        // Two that are equally high: no claim.
        assert_eq!(plain("A,N\nx,5\ny,5\nz,1").chart.title, "N");
        let d = title(&plain("Thing,Boats\nIn harbour,42"));
        assert_eq!((d.asset, d.fields[0].1.as_str(), d.fields[3].1.as_str()), ("title/stat-number", "42", "Boats, In harbour"));
    }

    #[test]
    fn many_names_become_the_largest_and_the_rest() {
        let rows = |head: &str, n: usize| (0..n).fold(head.to_string(), |a, i| a + &format!("\nTown {i},{}", i + 1));
        let s = plain(&rows("Town,Visitors", 12));
        assert_eq!((s.chart.labels.len(), s.chart.labels[6].as_str()), (7, "Others (6)"));
        assert_eq!(s.chart.series[0].values.iter().sum::<f64>(), 78.0);
        assert!(s.notes.iter().any(|n| n.contains("The other 6 are added up")), "{:?}", s.notes);
        // A mean of means would be a made-up figure.
        let s = plain(&rows("Town,Average age", 12));
        assert_eq!((s.chart.labels.len(), s.chart.labels.iter().any(|l| l.starts_with("Others"))), (6, false));
        assert!(suits(&rows("Town,Visitors", 30), Ask::default()).unwrap_err().contains("30 rows without dates"));
        let s = suits(&rows("Town,Visitors", 30), Ask { rows: vec!["Town 3".into(), "town 9".into()], ..Default::default() }).unwrap();
        assert_eq!(s.chart.labels, ["Town 3", "Town 9"]);
        assert_eq!(suits(&rows("Town,Visitors", 30), Ask { top: Some(3), ..Default::default() }).unwrap().chart.series[0].values, [30.0, 29.0, 28.0, 378.0]);
    }

    #[test]
    fn a_sum_is_not_a_part_and_units_do_not_mix() {
        let s = plain("Part,Cost\nWood,$5\nNails,$2\nTotal,$7");
        assert_eq!((s.chart.labels.len(), s.chart.unit.as_str()), (2, "$"));
        let s = plain("Car,Speed (km/h),Weight (kg)\nA,120,900\nB,140,1100");
        assert_eq!(s.chart.series.len(), 1);
        assert!(s.notes[0].contains("'Weight'"), "{:?}", s.notes);
        let both = Ask { columns: vec!["Speed".into(), "Weight".into()], ..Default::default() };
        assert!(suits("Car,Speed (km/h),Weight (kg)\nA,120,900\nB,140,1100", both).unwrap_err().contains("One scale cannot hold both"));
        let ring = |t: &str| suits(t, Ask { form: Some(ChartForm::Ring), ..Default::default() });
        assert!(ring("A,Share\nx,40%\ny,44%").unwrap_err().contains("84%"));
        assert!(ring("A,N\nx,-4\ny,4").is_err());
        assert!(suits("A,N\nx,4\ny,4", Ask { form: Some(ChartForm::Line), ..Default::default() }).is_err());
    }

    #[test]
    fn time_keeps_its_order_and_its_gaps() {
        let s = plain("Month,Sales\n2024-05-01,5\n2024-01-01,1\n2024-02-01,n/a\n2024-03-01,3\n2024-04-01,4");
        assert_eq!(s.chart.labels, ["Jan", "Mar", "Apr", "May"]);
        assert_eq!((s.at, s.subtitle.as_str()), (vec![0.0, 60.0, 91.0, 121.0], "Sales, 2024"));
        let s = plain("Month,Sales\n2023-12-01,5\n2024-01-01,1\n2024-02-01,2\n2024-03-01,3");
        assert_eq!((s.at.len(), s.chart.labels[0].as_str()), (0, "Dec 2023"));
        assert!(suits("Year,N\n2020,1\n2020,2\n2021,3", Ask::default()).unwrap_err().contains("'2020' stands in several rows"));
        for d in [-1.0, 0.0, 59.0, 11016.0, 19782.0, 47540.0] {
            let (y, m, q) = civil(d);
            assert_eq!(crate::table::days(y, m as u32, q as u32), Some(d));
        }
    }

    #[test]
    fn a_changed_file_is_told() {
        assert!(differences("names: N\na | 1\nb | 2", "names: N\na | 1\nb | 2").is_empty());
        let d = differences("names: N\na | 1\nb | 2", "names: N\na | 3\nc | 2");
        assert_eq!(d, ["'a': the film shows 1, the file says 3.", "'b' is in the film and not in the file any more.", "'c', 2, is new in the file."]);
    }

    #[test]
    fn noise_of_sums_is_not_written() {
        assert_eq!(write(0.1 + 0.2), "0.3");
        assert_eq!(write(1234567.25), "1234567.25");
    }
}
