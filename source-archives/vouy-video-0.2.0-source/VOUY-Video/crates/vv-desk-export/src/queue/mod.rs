//! The last column of Export: what is written now, what waits and what is done.

pub mod line;

use gpui::{AnyElement, App, AppContext, Context, ElementId, FocusHandle, IntoElement, MouseButton, MouseDownEvent, Render, SharedString, Window, canvas, div, prelude::*, px};
use vv_engine::{ExportJob, ExportRequest, ExportState};

use self::line::{Waiting, line, of_this_film, parts_said, plain, play, show, unfinished};
use super::export::plan::{bytes_name, codec_name, time_name};
use super::export::heading as title;
use crate::commands::command;
use crate::registry::Registry;
use crate::state::app;
use crate::theme::{R_BTN, R_CLIP, Sizes, Theme};
use crate::ui::{
    Button, DragGhost, GRID, GridMove, GridOpen, Item, Place, button, h, icon, item, nth, open_menu, outline, paint_picture, peak_dot, placeholder, progress, scroll_area, tip, v,
};

const NOTHING: &str = "Nothing is in the queue";

pub fn register(r: &mut Registry) {
    let some = |cx: &App| app(cx).read(cx).session.exports().iter().any(|j| !j.state.is_over()) || line::waits(cx);
    let over = |cx: &App| app(cx).read(cx).session.exports().iter().any(|j| j.state.is_over());
    r.command(
        command("queue.run", "Start or pause the export queue", "Export", "player-play", |_, cx| {
            let l = line(cx);
            let on = !busy(&l.read(cx).jobs(cx)) && !l.read(cx).on;
            l.update(cx, |l, cx| l.run(on, cx));
        })
        .needs(some, NOTHING),
    );
    r.command(command("queue.clear", "Clear finished exports", "Export", "x", |_, cx| line(cx).update(cx, |l, cx| l.clear(cx))).needs(over, "Nothing is finished"));
    r.command(command("queue.show", "Show the export queue", "Export", "list", |_, cx| app(cx).update(cx, |s, cx| s.show_tool("export", cx))).in_film());
}

fn busy(jobs: &[ExportJob]) -> bool {
    jobs.iter().any(|j| matches!(j.state, ExportState::Running))
}

/// A waiting film on its way to another place.
struct Moving(u64);

pub struct Queue {
    focus: FocusHandle,
    /// The row the arrow keys are on.
    on: Option<RowId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RowId {
    Job(u64),
    Waiting(u64),
}

impl Queue {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let l = line(cx);
        cx.observe(&l, |_, _, cx| cx.notify()).detach();
        Self { focus: cx.focus_handle(), on: None }
    }

    /// The arrow keys and Enter are its own while a row has the keyboard.
    pub fn has_keys(&self, window: &Window) -> bool {
        self.focus.is_focused(window) && self.on.is_some()
    }

    /// The rows in the order they are shown: what runs, what waits, what the last run left, what is over with the newest first.
    fn rows(jobs: &[ExportJob], waiting: &[Waiting]) -> Vec<RowId> {
        let open = jobs.iter().filter(|j| !j.state.is_over() && !unfinished(j)).map(|j| RowId::Job(j.id));
        let left = jobs.iter().filter(|j| unfinished(j)).map(|j| RowId::Job(j.id));
        let over = jobs.iter().rev().filter(|j| j.state.is_over()).map(|j| RowId::Job(j.id));
        open.chain(waiting.iter().map(|w| RowId::Waiting(w.id))).chain(left).chain(over).collect()
    }

    fn step(&mut self, m: &GridMove, cx: &mut Context<Self>) {
        let l = line(cx);
        let rows = Self::rows(&l.read(cx).jobs(cx), &l.read(cx).waiting);
        if m.2
            && let Some(RowId::Waiting(id)) = self.on
        {
            return l.update(cx, |l, cx| l.shift(id, m.1, cx));
        }
        let at = self.on.and_then(|r| rows.iter().position(|x| *x == r));
        let to = at.map_or(0, |a| (a as isize + m.1 + m.0).clamp(0, rows.len() as isize - 1) as usize);
        self.on = rows.get(to).copied();
        cx.notify();
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let l = line(cx);
        match self.on {
            Some(RowId::Waiting(id)) => l.update(cx, |l, cx| l.remove(id, cx)),
            Some(RowId::Job(id)) => {
                let Some(job) = l.read(cx).jobs(cx).into_iter().find(|j| j.id == id) else { return };
                l.update(cx, |l, cx| if job.state.is_over() { l.hide(id, cx) } else { l.stop(&job, cx) });
            }
            None => {}
        }
    }

    fn menu(job: Option<ExportJob>, waiting: Option<Waiting>, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
        let l = line(cx);
        let mut items: Vec<Item> = vec![];
        if let Some(w) = waiting {
            let id = w.id;
            let act = |f: fn(&mut line::Line, u64, &mut Context<line::Line>)| {
                let l = l.clone();
                move |_: &mut Window, cx: &mut App| l.update(cx, |l, cx| f(l, id, cx))
            };
            items.push(item("Export now", act(|l, id, cx| l.retry_waiting(id, cx))).icon("player-play").into());
            items.push(item("Move up", act(|l, id, cx| l.shift(id, -1, cx))).icon("chevron-up").note("Shift Up").into());
            items.push(item("Move down", act(|l, id, cx| l.shift(id, 1, cx))).icon("chevron-down").note("Shift Down").into());
            items.push(Item::Line);
            items.push(item("Remove", act(|l, id, cx| l.remove(id, cx))).icon("trash").danger().into());
        }
        if let Some(j) = job {
            let path = j.request.path.clone();
            let id = j.id;
            if j.state == ExportState::Done {
                let p = path.clone();
                items.push(item("Play", move |_, cx| play(&p, cx)).icon("player-play").into());
                let p = path.clone();
                items.push(item("Show in folder", move |_, cx| show(&p, cx)).icon("folder-open").into());
            }
            let p = path.clone();
            items.push(item("Copy the path", move |_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(p.display().to_string()))).icon("copy").into());
            if j.state.is_over() {
                let ours = of_this_film(id, cx);
                if ours || j.state == ExportState::Failed {
                    let (l2, j2) = (l.clone(), j.clone());
                    items.push(item(if ours { "Export again" } else { "Try again" }, move |_, cx| l2.update(cx, |l, cx| l.retry(&j2, cx))).icon("refresh").into());
                }
                items.push(Item::Line);
                items.push(item("Take off the list", move |_, cx| l.update(cx, |l, cx| l.hide(id, cx))).icon("x").into());
            } else {
                let left = unfinished(&j);
                if left {
                    let (l2, j2) = (l.clone(), j.clone());
                    items.push(item("Go on", move |_, cx| l2.update(cx, |l, cx| l.go_on(&j2, cx))).icon("player-play").into());
                }
                items.push(Item::Line);
                items.push(item(if left { "Take out" } else { "Stop" }, move |_, cx| l.update(cx, |l, cx| l.stop(&j, cx))).icon("stop").danger().into());
            }
        }
        // The menu takes the keyboard, and the column under it does not take it back.
        window.prevent_default();
        open_menu(Place::At(at), items, window, cx);
    }

    fn picture(r: &ExportRequest, cx: &mut App) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let image = line(cx).read(cx).image(r);
        let sound = r.settings.video.is_none();
        div()
            .relative()
            .flex_none()
            .w(s.w_list_thumb)
            .h(s.h_list_thumb)
            .rounded(R_CLIP)
            .overflow_hidden()
            .bg(if sound { t.lane } else { t.black })
            .child(match image {
                Some(image) => canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&image, b, true, R_CLIP, window)).absolute().size_full().into_any_element(),
                None => h().size_full().justify_center().child(icon(if sound { "wave" } else { "movie" }, 16., t.faint)).into_any_element(),
            })
            .into_any_element()
    }

    /// The picture, the name with one word at the right end, and under it what there is to say with one act.
    #[allow(clippy::too_many_arguments)]
    fn row(&self, id: RowId, element: ElementId, r: &ExportRequest, name: SharedString, word: AnyElement, said: Vec<AnyElement>, window: &Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let on = self.on == Some(id);
        let picture = Self::picture(r, cx);
        let path: SharedString = r.path.display().to_string().into();
        let head = h()
            .w_full()
            .gap(px(8.))
            .child(s.body.on(div()).id("name").flex_1().min_w_0().truncate().text_color(t.text).tooltip(tip(path, None)).child(name))
            .child(s.label.number().on(div()).flex_none().text_color(t.dim).child(word));
        h().id(element)
            .relative()
            .w_full()
            .items_start()
            .gap(px(10.))
            .px(px(8.))
            .py(px(if s.small { 4. } else { 6. }))
            .rounded(R_BTN)
            .when(on, |d| d.bg(t.raise))
            .hover(|s| s.bg(t.raise))
            .when(on && self.focus.is_focused(window) && window.last_input_was_keyboard(), |d| d.child(outline(R_BTN, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, window, cx| {
                    window.focus(&s.focus, cx);
                    s.on = Some(id);
                    cx.notify();
                }),
            )
            .child(div().pt(px(2.)).child(picture))
            .child(v().flex_1().min_w_0().gap(px(2.)).child(head).children(said))
    }

    fn job_row(&self, j: &ExportJob, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let l = line(cx);
        let small = |text: String| s.label.on(div()).text_color(t.dim).child(text);
        let act = |id: &'static str, label: &'static str| button(id, label).ghost();
        let under = |text: AnyElement, acts: Vec<Button>| h().w_full().gap(px(6.)).child(div().flex_1().min_w_0().child(text)).child(acts_of(acts)).into_any_element();
        let parts = app(cx).read(cx).session.export_parts(j.id).unwrap_or_default();
        let told = parts_said(&parts, j.state == ExportState::Done).map(|text| small(text).line_clamp(2).into_any_element());
        let part = if j.frames > 0 { j.frame as f32 / j.frames as f32 } else { 0. };
        let (word, said): (AnyElement, Vec<AnyElement>) = match j.state {
            ExportState::Paused if unfinished(j) => {
                let (a, b, go, out) = (l.clone(), l, j.clone(), j.clone());
                let acts = vec![
                    act("pause", "Go on").tip("Finished parts are kept").on_click(move |_, _, cx| a.update(cx, |l, cx| l.go_on(&go, cx))),
                    act("stop", "Take out").on_click(move |_, _, cx| b.update(cx, |l, cx| l.stop(&out, cx))),
                ];
                let there = parts.kept + parts.made;
                let text = if parts.all > 0 { format!("{there} of {} parts done", parts.all) } else { "The program was closed".into() };
                (div().child("Not finished").into_any_element(), vec![progress(Some(part), t.dim, cx).into_any_element(), under(small(text).line_clamp(2).into_any_element(), acts)])
            }
            ExportState::Running | ExportState::Paused => {
                let paused = j.state == ExportState::Paused;
                let (a, b, id, job) = (l.clone(), l.clone(), j.id, j.clone());
                let stop = act("stop", "Stop").on_click(move |_, _, cx| b.update(cx, |l, cx| l.stop(&job, cx)));
                if let Some(stuck) = j.stuck() {
                    // Its speed and its time say nothing now. What it waits for does.
                    (div().child("Stands still").into_any_element(), vec![progress(Some(part), t.dim, cx).into_any_element(), under(small(stuck.into()).text_color(t.text).line_clamp(2).into_any_element(), vec![stop])])
                } else {
                    let hold = act("pause", if paused { "Go on" } else { "Pause" }).on_click(move |_, _, cx| {
                        app(cx).read(cx).session.pause_export(id, !paused);
                        a.update(cx, |_, cx| cx.notify());
                    });
                    let measuring = j.note.starts_with("Measuring");
                    // The first frames open every file and say nothing about the rest.
                    let text = match j.seconds_left.filter(|_| j.frame >= 24) {
                        _ if paused => "Paused".into(),
                        _ if measuring => "Measuring the loudness".into(),
                        None => "Starting".into(),
                        Some(left) if j.speed >= 1. && !s.small => format!("{} left, {:.0} fps", time_name(left), j.speed),
                        Some(left) => format!("{} left", time_name(left)),
                    };
                    let word = if measuring { String::new() } else { format!("{:.0} %", part * 100.) };
                    (div().text_color(t.text).child(word).into_any_element(), vec![progress(if measuring { None } else { Some(part) }, t.dim, cx).into_any_element(), under(small(text).line_clamp(2).into_any_element(), vec![hold, stop])].into_iter().chain(told).collect())
                }
            }
            ExportState::Waiting => {
                let job = j.clone();
                let off = act("leave", "Take out").on_click(move |_, _, cx| l.update(cx, |l, cx| l.stop(&job, cx)));
                (div().child("Next").into_any_element(), vec![under(small(what(&j.request)).truncate().into_any_element(), vec![off])])
            }
            ExportState::Done => {
                let path = j.request.path.clone();
                let at = l.read(cx).written_at(j.id).map_or(String::new(), |at| format!(", written at {at}"));
                let folder = act("show", if s.small { "Show" } else { "Show in folder" }).tip("Show in folder").on_click(move |_, _, cx| show(&path, cx));
                let mut said = vec![under(small(format!("{}{at}", bytes_name(j.size_bytes as f64))).line_clamp(2).into_any_element(), vec![folder])];
                said.extend(told);
                if !j.note.trim().is_empty() {
                    said.push(h().items_start().gap(px(6.)).child(div().flex_none().pt(px(5.)).child(peak_dot(cx))).child(small(j.note.clone()).flex_1().min_w_0().text_color(t.text)).into_any_element());
                }
                (div().child("Done").into_any_element(), said)
            }
            ExportState::Failed | ExportState::Cancelled => {
                let job = j.clone();
                let again = act("again", "Try again").on_click(move |_, _, cx| l.update(cx, |l, cx| l.retry(&job, cx)));
                if j.state == ExportState::Failed {
                    let why = plain(j.error.as_deref().unwrap_or("Something went wrong."));
                    (h().gap(px(6.)).child(peak_dot(cx)).child("Failed").into_any_element(), vec![under(small(why).text_color(t.text).into_any_element(), vec![again])])
                } else {
                    // The engine takes up to a few seconds to let go of a film.
                    let text = if j.took > 0. || j.frame == 0 { what(&j.request) } else { "Letting go of the files".into() };
                    // It cannot be asked for again once its film is closed.
                    let again = of_this_film(j.id, cx).then_some(again).into_iter().collect();
                    (div().child("Stopped").into_any_element(), vec![under(small(text).into_any_element(), again)])
                }
            }
        };
        let job = j.clone();
        self.row(RowId::Job(j.id), nth("job", j.id), &j.request, j.name.clone().into(), word, said, window, cx)
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| Self::menu(Some(job.clone()), None, e.position, window, cx))
            .into_any_element()
    }

    fn waiting_row(&self, w: &Waiting, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let l = line(cx);
        let (id, a, b) = (w.id, l.clone(), l.clone());
        let small = |text: String| s.label.on(div()).flex_1().min_w_0().text_color(t.dim).child(text);
        let (word, text, act) = match &w.error {
            Some(e) => {
                let again = button("again", "Try again").on_click(move |_, _, cx| a.update(cx, |l, cx| l.retry_waiting(id, cx)));
                (h().gap(px(6.)).child(peak_dot(cx)).child("Failed").into_any_element(), small(plain(e)).text_color(t.text), again)
            }
            None => {
                let out = button("out", "Take out").on_click(move |_, _, cx| b.update(cx, |l, cx| l.remove(id, cx)));
                (div().child("Waits").into_any_element(), small(what(&w.request)).truncate(), out)
            }
        };
        let said = h().w_full().gap(px(6.)).child(text).child(acts_of(vec![act.ghost()])).into_any_element();
        let name: SharedString = w.request.path.file_name().unwrap_or_default().to_string_lossy().into_owned().into();
        let (label, copy) = (name.clone(), w.clone());
        self.row(RowId::Waiting(id), nth("waiting", id), &w.request, name, word, vec![said], window, cx)
            .cursor_grab()
            .on_drag(Moving(id), move |_, at, _, cx| cx.new(|_| DragGhost { label: label.clone(), icon: "movie", count: 1, at }))
            .drag_over::<Moving>(move |s, _, _, _| s.bg(t.hover))
            .on_drop(move |m: &Moving, _, cx| l.update(cx, |l, cx| l.move_to(m.0, Some(id), cx)))
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| Self::menu(None, Some(copy.clone()), e.position, window, cx))
            .into_any_element()
    }
}

/// The acts of a film, in the line of what is said of it. Their words end where the word above them ends.
fn acts_of(acts: Vec<Button>) -> gpui::Div {
    h().flex_none().my(px(-3.)).mr(px(-12.)).children(acts)
}

/// The format of a waiting film in a few words.
fn what(r: &ExportRequest) -> String {
    let s = &r.settings;
    let size = match (s.width, s.height) {
        (Some(w), Some(h)) if s.video.is_some() => format!("{w} \u{d7} {h}, "),
        (Some(w), None) if s.video.is_some() => format!("{w} wide, "),
        _ => String::new(),
    };
    format!("{size}{}", codec_name(s))
}

/// What the heading says at its right end.
fn state(jobs: &[ExportJob], waiting: usize) -> String {
    let next = jobs.iter().filter(|j| j.state == ExportState::Waiting).count() + waiting;
    let left = jobs.iter().filter(|j| unfinished(j)).count();
    match jobs.iter().find(|j| matches!(j.state, ExportState::Running | ExportState::Paused) && !unfinished(j)) {
        Some(j) if j.state == ExportState::Paused => "paused".into(),
        Some(_) if next > 0 => format!("1 is being written, {next} to go"),
        Some(_) => "1 is being written".into(),
        None if next == 1 => "1 waits".into(),
        None if next > 0 => format!("{next} wait"),
        None if left == 1 => "1 is not finished".into(),
        None if left > 0 => format!("{left} are not finished"),
        None => String::new(),
    }
}

impl Render for Queue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = *Sizes::get(cx);
        let l = line(cx);
        let (jobs, waiting) = (l.read(cx).jobs(cx), l.read(cx).waiting.clone());
        let head = title("Queue", state(&jobs, waiting.len()), cx).mx(s.margin);
        let broken = app(cx).read(cx).session.exports_left_out();
        if jobs.is_empty() && waiting.is_empty() && broken.is_none() {
            return v().size_full().child(head).child(div().flex_1().child(placeholder("No exports yet.\nYou can keep editing while one is written.", None, cx))).into_any_element();
        }
        let running = busy(&jobs);
        let paused = jobs.iter().any(|j| j.state == ExportState::Paused && !unfinished(j));
        let left = jobs.iter().filter(|j| unfinished(j)).count();
        let over = jobs.iter().any(|j| j.state.is_over()) || waiting.iter().any(|w| w.error.is_some());
        let mut list: Vec<AnyElement> = vec![];
        for j in jobs.iter().filter(|j| !j.state.is_over() && !unfinished(j)) {
            list.push(self.job_row(j, window, cx));
        }
        for w in &waiting {
            list.push(self.waiting_row(w, window, cx));
        }
        if waiting.len() > 1 {
            let (end, t) = (l.clone(), *Theme::get(cx));
            let last = div().id("end").h(px(8.)).rounded_full().drag_over::<Moving>(move |s, _, _, _| s.bg(t.hover));
            list.push(last.on_drop(move |m: &Moving, _, cx| end.update(cx, |l, cx| l.move_to(m.0, None, cx))).into_any_element());
        }
        for j in jobs.iter().filter(|j| unfinished(j)) {
            list.push(self.job_row(j, window, cx));
        }
        for j in jobs.iter().rev().filter(|j| j.state.is_over()) {
            list.push(self.job_row(j, window, cx));
        }
        if let Some(text) = broken {
            list.push(s.label.on(div()).px(px(8.)).py(px(4.)).text_color(Theme::get(cx).dim).child(text).into_any_element());
        }
        // One film has its own "Pause". The queue has one when more of them wait.
        let alone = waiting.is_empty() && !jobs.iter().any(|j| !j.state.is_over() && !unfinished(j));
        let run = (!waiting.is_empty() || paused || alone && left > 1).then(|| {
            let label = match (running, paused) {
                (true, _) => "Pause the queue",
                (_, true) => "Go on",
                _ if alone => "Go on with all",
                _ => "Start the queue",
            };
            button("run", label).command("queue.run")
        });
        let clear = over.then(|| button("clear", "Clear finished").ghost().command("queue.clear"));
        let foot = (run.is_some() || clear.is_some()).then(|| h().flex_none().px(s.margin).pt(px(6.)).gap(px(8.)).when(run.is_none(), |d| d.ml(px(-12.))).children(run).children(clear));
        v().id("queue")
            .key_context(GRID)
            .track_focus(&self.focus)
            .size_full()
            .on_action(cx.listener(|s, m: &GridMove, _, cx| s.step(m, cx)))
            .on_action(cx.listener(|s, _: &GridOpen, _, cx| {
                if let Some(RowId::Job(id)) = s.on
                    && let Some(j) = line(cx).read(cx).jobs(cx).into_iter().find(|j| j.id == id && j.state == ExportState::Done)
                {
                    play(&j.request.path, cx);
                }
            }))
            .on_action(cx.listener(|s, a: &crate::commands::Do, _, cx| if a.0 == "edit.delete" { s.delete(cx) } else { cx.propagate() }))
            .child(head)
            .child(div().flex_1().min_h_0().child(scroll_area("rows").on(Theme::get(cx).bg).child(v().px(s.margin - px(8.)).pb(px(4.)).children(list))))
            .children(foot)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_go_from_running_to_done() {
        let request = ExportRequest {
            sequence: 1,
            path: "/x/a.mp4".into(),
            settings: Default::default(),
            range: None,
            burn_captions: true,
            caption_files: vec![],
            loudness: None,
            overwrite: false,
        };
        let job = |id, state| ExportJob {
            id,
            name: "a".into(),
            request: request.clone(),
            state,
            frame: 0,
            frames: 1,
            speed: 0.,
            seconds_left: None,
            error: None,
            size_bytes: 0,
            note: String::new(),
            took: 0.,
            held: None,
        };
        let jobs = [job(1, ExportState::Done), job(2, ExportState::Failed), job(3, ExportState::Running), job(4, ExportState::Waiting)];
        let left = ExportJob { held: Some(vv_engine::Held::Left), ..job(5, ExportState::Paused) };
        assert_eq!(state(&[left.clone()], 0), "1 is not finished");
        assert_eq!(state(&[left.clone(), job(6, ExportState::Running)], 0), "1 is being written");
        assert_eq!(Queue::rows(&[left, job(6, ExportState::Running), job(7, ExportState::Done)], &[]), [RowId::Job(6), RowId::Job(5), RowId::Job(7)]);
        let waiting = [Waiting { id: 1, request: request.clone(), error: None }];
        assert_eq!(state(&jobs, 1), "1 is being written, 2 to go");
        assert_eq!(state(&jobs[..2], 1), "1 waits");
        assert_eq!(Queue::rows(&jobs, &waiting), [RowId::Job(3), RowId::Job(4), RowId::Waiting(1), RowId::Job(2), RowId::Job(1)]);
    }
}
