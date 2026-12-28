//! The chart of a table: a CSV file that is dropped onto the film asks here how it is shown. The chart is the one that the
//! tool `chart_make` makes, and it remembers its file.

use std::path::{Path, PathBuf};

use gpui::{App, AppContext, Context, Entity, FocusHandle, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use serde_json::{Value as Json, json};
use vv_core::papers::ChartForm;
use vv_engine::ai::planners::charts::{self, Ask, Suited};
use vv_engine::ai::table::{self, Hints, Table};

use crate::commands::command;
use crate::file_dialog::Want;
use crate::registry::Registry;
use crate::state::{Page, app, file_name};
use crate::theme::{BW, R_POP, Sizes, Theme};
use crate::ui::{Accept, Choose, Kind, Place, TextInput, Tone, act_top, button, close_top, field, h, name_top, open_layer, property_row, select, spacer, toast, v};
use crate::{files, tool_call};

const FORMS: [(&str, Option<ChartForm>); 4] = [("What suits it", None), ("Bars", Some(ChartForm::Bars)), ("Line", Some(ChartForm::Line)), ("Ring", Some(ChartForm::Ring))];
const ROWS: [(&str, Option<usize>); 3] = [("All", None), ("The 5 largest", Some(5)), ("The 10 largest", Some(10))];

pub fn register(r: &mut Registry) {
    let editor = |cx: &App| app(cx).read(cx).page == Page::Editor;
    r.command(
        command("table.chart", "Make a chart from a table", "Tools", "chart-bar", |window, cx| {
            files::pick(Want::file("Read a table", vec!["csv", "tsv"]), window, cx, open)
        })
        .needs(editor, "Open a film first"),
    );
    r.command(command("table.renew", "Read the table of this chart again", "Tools", "refresh", |_, cx| renew(cx)).needs(|cx| from_file(cx).is_some(), "Select a chart that was made from a file"));
}

/// The selected chart, when it remembers a file.
fn from_file(cx: &App) -> Option<vv_core::Id> {
    let (_, c) = app(cx).read(cx).primary()?;
    let from: Json = serde_json::from_str(c.made.as_ref()?.fields.get("table")?).ok()?;
    from["path"].as_str().filter(|p| !p.is_empty()).map(|_| c.id)
}

fn renew(cx: &mut App) {
    let Some(id) = from_file(cx) else { return };
    tool_call::run("Drawing the chart", "chart_make", json!({ "clip": id }), |_, out, cx| told(out, "The chart shows its table as it is now.", cx), cx);
}

/// Says how it went, with the first thing to know about the table.
fn told(out: Result<Json, String>, good: &str, cx: &mut App) {
    match out {
        Ok(v) => {
            let note = v["notes_on_table"][0].as_str();
            toast(Tone::Good, note.map_or(good.to_string(), |n| format!("{good} {n}")), cx)
        }
        Err(why) if why.is_empty() => {}
        Err(why) => toast(Tone::Warn, why, cx),
    }
}

fn load(p: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(p).map_err(|e| e.to_string())?.len();
    if size > table::MOST_BYTES as u64 {
        return Err(format!("It is {} MB, and up to {} MB can be read.", size >> 20, table::MOST_BYTES >> 20));
    }
    std::fs::read(p).map_err(|e| e.to_string())
}

/// What is chosen on the sheet.
#[derive(Clone, Default)]
struct Choice {
    hints: Hints,
    form: usize,
    labels: Option<String>,
    figures: Option<String>,
    rows: usize,
    title: String,
    at_end: bool,
}

impl Choice {
    fn ask(&self) -> Ask {
        Ask {
            form: FORMS[self.form].1,
            labels: self.labels.clone(),
            columns: self.figures.iter().cloned().collect(),
            top: ROWS[self.rows].1,
            title: Some(self.title.trim().to_string()).filter(|t| !t.is_empty()),
            ..Default::default()
        }
    }

    /// For `chart_make`. What was left as it is, the tool chooses itself.
    fn arguments(&self, path: &Path, playhead: i64) -> Json {
        let mut a = json!({ "path": path.to_string_lossy(), "start": if self.at_end { "end".into() } else { format!("{playhead}f") } });
        if let Some(f) = self.form.checked_sub(1) {
            a["form"] = ["bars", "line", "ring"][f].into();
        }
        if let Some(l) = &self.labels {
            a["labels"] = l.as_str().into();
        }
        if let Some(c) = &self.figures {
            a["columns"] = json!([c]);
        }
        if let Some(n) = ROWS[self.rows].1 {
            a["top"] = n.into();
        }
        if !self.title.trim().is_empty() {
            a["title"] = self.title.trim().into();
        }
        if let Some(d) = self.hints.decimal {
            a["decimal"] = if d == ',' { "comma" } else { "point" }.into();
        }
        if let Some(d) = self.hints.day_first {
            a["dates"] = if d { "day_first" } else { "month_first" }.into();
        }
        a
    }
}

/// What the table asks a person: whether it is about the decimals, and about the dates.
fn asked(question: Option<&str>) -> (bool, bool) {
    question.map_or((false, false), |q| (q.contains("decimal"), q.contains("day_first")))
}

/// The question without the words for a tool.
fn plain(text: &str) -> &str {
    ["Say what stands before", "Say which: dates"].iter().find_map(|s| text.find(s)).map_or(text, |i| text[..i].trim_end())
}

pub struct Sheet {
    path: PathBuf,
    bytes: Vec<u8>,
    /// Files that are asked after this one.
    rest: Vec<PathBuf>,
    choice: Choice,
    table: Table,
    suited: Result<Suited, String>,
    title: Entity<TextInput>,
    focus: FocusHandle,
}

/// Asks for the chart of each file, one after the other.
pub fn open(mut paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    if paths.is_empty() {
        return;
    }
    let path = paths.remove(0);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let p = path.clone();
        let read = cx.background_executor().spawn(async move {
            let bytes = load(&p)?;
            table::from_bytes(&file_name(&p), &bytes, Hints::default()).map(|t| (bytes, t))
        });
        let read = read.await;
        handle
            .update(cx, |_, window, cx| match read {
                Ok((bytes, table)) => show(path, bytes, table, paths, window, cx),
                Err(why) => {
                    toast(Tone::Warn, format!("{} cannot be shown as a chart. {why}", file_name(&path)), cx);
                    open(paths, window, cx)
                }
            })
            .ok();
    })
    .detach();
}

fn show(path: PathBuf, bytes: Vec<u8>, table: Table, rest: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let title = cx.new(|cx| TextInput::new("", cx));
        cx.observe(&title, |s: &mut Sheet, i, cx| {
            let text = i.read(cx).text().to_string();
            if s.choice.title != text {
                s.choice.title = text;
                s.suit(cx);
            }
        })
        .detach();
        let mut s = Sheet { path, bytes, rest, choice: Choice::default(), table, suited: Err(String::new()), title, focus: cx.focus_handle() };
        s.suit(cx);
        s
    });
    let focus = view.read(cx).focus.clone();
    open_layer(Kind::Dialog, Place::Upper, view, focus, window, cx);
    name_top("The chart of a table", cx);
    act_top("Add the chart", cx);
}

impl Sheet {
    fn suit(&mut self, cx: &mut Context<Self>) {
        self.suited = charts::suit(&self.table, &self.choice.ask());
        // The heading that the chart gets by itself stands in the empty field.
        if let (Ok(s), true) = (&self.suited, self.choice.title.trim().is_empty()) {
            let own = s.chart.title.clone();
            let title = self.title.clone();
            cx.defer(move |cx| title.update(cx, |i, cx| i.set_placeholder(own, cx)));
        }
        cx.notify();
    }

    fn read_again(&mut self, cx: &mut Context<Self>) {
        if let Ok(t) = table::from_bytes(&file_name(&self.path), &self.bytes, self.choice.hints) {
            self.table = t;
        }
        self.suit(cx);
    }

    fn next(&self, window: &mut Window, cx: &mut Context<Self>) {
        let rest = self.rest.clone();
        window.defer(cx, move |window, cx| {
            close_top(window, cx);
            open(rest, window, cx);
        });
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.suited.is_err() {
            return;
        }
        let arguments = self.choice.arguments(&self.path, app(cx).read(cx).playhead());
        self.next(window, cx);
        cx.defer(move |cx| {
            tool_call::run(
                "Drawing the chart",
                "chart_make",
                arguments,
                |s, out, cx| {
                    if let Some(id) = out.as_ref().ok().and_then(|v| v["clip"]["id"].as_u64()) {
                        s.set_clips(vec![id], cx);
                        s.set_area("timeline", cx);
                    }
                    told(out, "The chart is in the film.", cx)
                },
                cx,
            )
        });
    }

    fn pick(&self, id: &'static str, label: &'static str, names: Vec<String>, on: Option<usize>, set: fn(&mut Sheet, usize, &mut Context<Self>), cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let me = cx.entity();
        let choices = names.into_iter().map(Choose::from).collect();
        property_row(id, label).value(select(id, choices, on, move |i, _, cx| me.update(cx, |s, cx| set(s, i, cx))).wide())
    }

    /// Columns to choose from, after "What suits it".
    fn columns(&self, figures: bool) -> Vec<String> {
        let number = |k: table::Kind| matches!(k, table::Kind::Number | table::Kind::Percent);
        self.table.columns.iter().filter(|c| !figures || number(c.kind)).map(|c| c.name.clone()).collect()
    }
}

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let dim = |text: SharedString| z.body.on(div()).text_color(t.dim).child(text);
        let c = self.choice.clone();
        let named = |all: &[String]| std::iter::once(FORMS[0].0.to_string()).chain(all.iter().cloned()).collect::<Vec<_>>();
        let place = |all: &[String], on: &Option<String>| Some(on.as_ref().and_then(|n| all.iter().position(|x| x == n)).map_or(0, |i| i + 1));
        let (names, figures) = (self.columns(false), self.columns(true));
        let (decimals, dates) = asked(self.table.question.as_deref());
        let mut rows = v().gap(z.gap_rows).pt(px(8.));
        if decimals || c.hints.decimal.is_some() {
            let on = c.hints.decimal.map(|d| (d == ',') as usize);
            rows = rows.child(self.pick("decimal", "Before decimals", vec!["A point".into(), "A comma".into()], on, |s, i, cx| {
                s.choice.hints.decimal = Some(['.', ','][i]);
                s.read_again(cx)
            }, cx));
        }
        if dates || c.hints.day_first.is_some() {
            let on = c.hints.day_first.map(|d| !d as usize);
            rows = rows.child(self.pick("dates", "Dates begin", vec!["With the day".into(), "With the month".into()], on, |s, i, cx| {
                s.choice.hints.day_first = Some(i == 0);
                s.read_again(cx)
            }, cx));
        }
        rows = rows
            .child(self.pick("form", "Shown as", FORMS.iter().map(|f| f.0.to_string()).collect(), Some(c.form), |s, i, cx| {
                s.choice.form = i;
                s.suit(cx)
            }, cx))
            .child(self.pick("figures", "Figures", named(&figures), place(&figures, &c.figures), |s, i, cx| {
                s.choice.figures = i.checked_sub(1).and_then(|i| s.columns(true).get(i).cloned());
                s.suit(cx)
            }, cx))
            .child(self.pick("names", "Names or dates", named(&names), place(&names, &c.labels), |s, i, cx| {
                s.choice.labels = i.checked_sub(1).and_then(|i| s.columns(false).get(i).cloned());
                s.suit(cx)
            }, cx))
            .child(self.pick("rows", "Rows", ROWS.iter().map(|r| r.0.to_string()).collect(), Some(c.rows), |s, i, cx| {
                s.choice.rows = i;
                s.suit(cx)
            }, cx))
            .child(property_row("title", "Heading").value(div().w(px(240.)).child(field(&self.title))))
            .child(self.pick("place", "Put it", vec!["At the playhead".into(), "At the end".into()], Some(c.at_end as usize), |s, i, cx| {
                s.choice.at_end = i == 1;
                cx.notify()
            }, cx));
        // Why it looks as it does and what was left out, or what keeps it from being drawn.
        let said = match &self.suited {
            Ok(s) => std::iter::once(&s.reason).chain(&s.notes).chain(&self.table.doubts).filter(|r| *r != "As asked.").take(3).cloned().collect::<Vec<_>>().join(" "),
            Err(why) => plain(why).to_string(),
        };
        let off = self.suited.as_ref().err().map(|e| SharedString::from(plain(e).trim_end_matches('.').to_string()));
        let size = format!("{} rows, {} columns", self.table.rows.len(), self.table.columns.len());
        v().key_context("Dialog")
            .track_focus(&self.focus)
            .on_action(cx.listener(|s, _: &Accept, window, cx| s.go(window, cx)))
            .w(px(440.))
            .p(px(20.))
            .gap(px(8.))
            .rounded(R_POP)
            .bg(t.pop)
            .border(BW)
            .border_color(t.line2)
            .shadow(t.shadow_pop.boxes())
            .text_color(t.text)
            .child(z.title.on(div()).truncate().child(format!("Chart from {}", file_name(&self.path))))
            .child(dim(size.into()))
            .child(rows)
            .when(!said.is_empty(), |d| d.child(z.label.on(div()).pt(px(4.)).text_color(if off.is_some() { t.text } else { t.dim }).line_clamp(5).child(said)))
            .child(
                h().pt(px(12.))
                    .gap(px(8.))
                    .child(spacer())
                    .child(button("cancel", "Cancel").on_click(cx.listener(|s, _, window, cx| s.next(window, cx))))
                    .child(button("add", "Add the chart").primary().key("Enter").off(off).on_click(cx.listener(|s, _, window, cx| s.go(window, cx)))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_gets_what_was_chosen_and_nothing_else() {
        let p = Path::new("/x/visitors.csv");
        assert_eq!(Choice::default().arguments(p, 48), json!({ "path": "/x/visitors.csv", "start": "48f" }));
        let c = Choice {
            hints: Hints { decimal: Some(','), day_first: Some(false) },
            form: 3,
            labels: Some("Town".into()),
            figures: Some("Visitors".into()),
            rows: 1,
            title: " Summer ".into(),
            at_end: true,
        };
        let all = json!({ "path": "/x/visitors.csv", "start": "end", "form": "ring", "labels": "Town", "columns": ["Visitors"], "top": 5, "title": "Summer", "decimal": "comma", "dates": "month_first" });
        assert_eq!(c.arguments(p, 0), all);
        assert_eq!((c.ask().form, c.ask().top), (Some(ChartForm::Ring), Some(5)));
    }

    #[test]
    fn a_question_of_the_table_is_asked_of_the_person() {
        let read = |hints| table::from_text("a.csv", "Town;Weight\nBergen;1,234\nOslo;2,345", hints).unwrap();
        let t = read(Hints::default());
        assert_eq!(asked(t.question.as_deref()), (true, false), "{:?}", t.question);
        let why = charts::suit(&t, &Ask::default()).unwrap_err();
        assert!(!plain(&why).contains("comma") && plain(&why).ends_with('.'), "{why}");
        assert!(charts::suit(&read(Hints { decimal: Some(','), day_first: None }), &Ask::default()).is_ok());
        let dates = table::from_text("b.csv", "Day,Boats\n03/04/2024,5\n05/06/2024,7", Hints::default()).unwrap();
        assert_eq!(asked(dates.question.as_deref()), (false, true), "{:?}", dates.question);
    }
}
