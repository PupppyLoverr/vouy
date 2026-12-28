//! The timer for the task a person works on. It lives in the state of the
//! workspace, so it goes on when the window was closed.

use crate::fonts::MEDIUM;
use crate::icons;
use crate::kit::{Txt, digits, focus_ring, length_text, tooltip, touch};
use crate::parts::named;
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::tasks::{Task, TaskView};
use core_model::{Id, Ref, RefKind, Workspace, time};
use eframe::egui;
use egui::{CornerRadius, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::time::Duration;

/// How often it is written down that the timer still runs.
const BEAT: i64 = 60;
/// A window that was away for less than this was only opened again.
const AWAY: i64 = 2 * BEAT;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timer {
    pub task: Option<Id>,
    /// Since when it runs, or nothing while it rests.
    started: Option<Timestamp>,
    /// Seconds from before that.
    banked: i64,
    /// When it was last written down that it runs.
    beat: Option<Timestamp>,
    /// It has spoken of a rest.
    spoke: bool,
    /// A message asks how much of the time while the app was closed counts.
    asks: bool,
}

impl Timer {
    pub fn read(ws: &Workspace) -> Self {
        let Some(saved) = ws.state("timer") else { return Self::default() };
        let at = |key: &str| saved.get(key).and_then(Value::as_str).and_then(|at| at.parse::<Timestamp>().ok());
        let task = saved.get("task").and_then(Value::as_str).and_then(Id::parse);
        let runs = saved.get("running").and_then(Value::as_bool).unwrap_or(false);
        Self {
            task: task.filter(|id| ws.tasks.get(id).is_some()),
            started: at("started").filter(|_| runs),
            banked: saved.get("banked_seconds").and_then(Value::as_i64).unwrap_or(0).max(0),
            beat: at("beat"),
            spoke: false,
            asks: false,
        }
    }

    pub fn is_running(&self) -> bool {
        self.task.is_some() && self.started.is_some()
    }

    /// Seconds of work until `now`.
    pub fn seconds(&self, now: Timestamp) -> i64 {
        self.banked + self.started.map_or(0, |at| now.duration_since(at).as_secs().max(0))
    }

    fn write(&self) -> Value {
        let Some(task) = &self.task else { return Value::Null };
        let mut out = json!({"task": task, "banked_seconds": self.banked, "running": self.started.is_some()});
        for (key, at) in [("started", self.started), ("beat", self.beat)] {
            if let Some(at) = at {
                out[key] = at.to_string().into();
            }
        }
        out
    }
}

fn minutes(seconds: i64) -> u32 {
    ((seconds + 30) / 60).max(0) as u32
}

/// `24:10`, and `1:05` from an hour on.
pub fn clock(seconds: i64) -> String {
    let (minutes, rest) = (seconds / 60, seconds % 60);
    if minutes < 60 { format!("{minutes:02}:{rest:02}") } else { format!("{}:{:02}", minutes / 60, minutes % 60) }
}

impl Shell {
    fn keep_timer(&mut self) {
        let state = self.timer.write();
        if !state.is_null() || self.ws.state("timer").is_some() {
            self.ws.set_state("timer", state);
        }
    }

    /// Takes away the messages about work that is over. Who goes on without an
    /// answer keeps the time that is sure.
    fn drop_timer_offers(&mut self) {
        self.timer.asks = false;
        self.toasts.drop_offers(|cmd| matches!(cmd, Cmd::KeepTime(_) | Cmd::PauseTimer));
    }

    /// The icon, the name and what is done by the button that starts the timer
    /// for a task, or pauses it.
    pub fn timer_button(&self, task: &Id) -> (&'static str, &'static str, Cmd) {
        if self.timer.is_running() && self.timer.task.as_ref() == Some(task) {
            ("pause", "Pause the timer", Cmd::PauseTimer)
        } else {
            ("play", "Start the timer", Cmd::StartTimer(task.clone()))
        }
    }

    /// Writes down that it still runs, for the next start.
    pub fn beat(&mut self) {
        if self.timer.is_running() {
            self.timer.beat = Some(time::now());
            self.keep_timer();
        }
    }

    pub fn start_timer(&mut self, task: &Id) {
        let now = time::now();
        self.drop_timer_offers();
        if self.timer.task.as_ref() != Some(task) {
            self.stop_timer();
            if self.ws.tasks.get(task).is_none_or(Task::is_done) {
                return;
            }
        }
        if self.timer.started.is_none() {
            self.timer.task = Some(task.clone());
            (self.timer.started, self.timer.beat, self.timer.spoke) = (Some(now), Some(now), false);
        }
        self.keep_timer();
    }

    pub fn pause_timer(&mut self) {
        self.drop_timer_offers();
        self.timer.banked = self.timer.seconds(time::now());
        (self.timer.started, self.timer.beat) = (None, None);
        self.keep_timer();
    }

    /// Ends the work on the task and adds its whole minutes to it.
    pub fn stop_timer(&mut self) {
        self.drop_timer_offers();
        let worked = minutes(self.timer.seconds(time::now()));
        let timer = std::mem::take(&mut self.timer);
        if let Some(task) = timer.task.filter(|_| worked > 0) {
            let name = self.ws.tasks.get(&task).map_or(String::new(), |task| named(&task.title).to_string());
            self.ws.change::<Task>(&format!("Worked {worked} min on {name}"), &task, |task| task.add_spent(worked));
        }
        self.keep_timer();
    }

    /// The task a person means without saying which: the one that is open, or
    /// the first one of the view.
    pub fn task_at_hand(&self) -> Option<Id> {
        let open = |id: &Id| self.ws.tasks.get(id).is_some_and(|task| !task.is_done());
        let peek = self.peek.as_ref().filter(|peek| peek.kind == RefKind::Task).map(|peek| peek.id.clone());
        let first = || {
            let view = match &self.route {
                Route::Tasks(view) => view.clone(),
                Route::Project(id, _) => TaskView::Project(id.clone()),
                _ => TaskView::Today,
            };
            view.select(self.ws.tasks.items(), self.today).first().map(|task| task.id.clone())
        };
        peek.filter(open).or_else(first).filter(open)
    }

    pub fn toggle_timer(&mut self) {
        if self.timer.is_running() {
            return self.stop_timer();
        }
        match self.timer.task.clone().or_else(|| self.task_at_hand()) {
            Some(task) => self.start_timer(&task),
            None => self.toasts.info("There is no open task here to start the timer for."),
        }
    }

    /// The answer about a timer that ran on.
    pub fn keep_time(&mut self, minutes: u32) {
        if std::mem::take(&mut self.timer.asks) {
            (self.timer.banked, self.timer.started) = (i64::from(minutes) * 60, None);
            self.stop_timer();
        }
    }

    /// Asks what counts when the window was closed while the timer ran.
    pub fn ask_about_timer(&mut self) {
        let now = time::now();
        let (Some(started), true) = (self.timer.started, self.timer.is_running()) else { return };
        let beat = self.timer.beat.unwrap_or(started).max(started);
        let away = now.duration_since(beat).as_secs();
        if away < AWAY {
            return;
        }
        let (all, until) = (minutes(self.timer.seconds(now)), minutes(self.timer.seconds(beat)));
        (self.timer.banked, self.timer.started, self.timer.beat) = (self.timer.seconds(beat), None, None);
        self.timer.asks = true;
        self.keep_timer();
        let keep = Cmd::KeepTime(until);
        let words = format!("Keep {}", length_text(until));
        let actions = vec![(words.as_str(), keep.clone()), ("All", Cmd::KeepTime(all))];
        self.toasts.ask(format!("The timer ran on for {}.", length_text((away / 60) as u32)), actions, Some(keep));
    }

    /// Looks after the timer between frames. Returns when it wants to be called
    /// again.
    pub fn tick_timer(&mut self) -> Option<Duration> {
        let task = self.timer.task.clone()?;
        if self.ws.tasks.get(&task).is_none_or(Task::is_done) {
            self.stop_timer();
            return None;
        }
        let started = self.timer.started?;
        let now = time::now();
        if self.timer.beat.is_none_or(|beat| now.duration_since(beat).as_secs() >= BEAT) {
            self.timer.beat = Some(now);
            self.keep_timer();
        }
        let worked = now.duration_since(started).as_secs();
        if let Some(rest) = self.config.rest_after.filter(|rest| *rest > 0)
            && worked >= i64::from(rest) * 60
            && !std::mem::replace(&mut self.timer.spoke, true)
        {
            let text = format!("{rest} minutes. Time for a short rest?");
            self.toasts.offer(text, "Pause", Cmd::PauseTimer);
            self.toasts.sign("timer");
        }
        Some(Duration::from_secs(BEAT as u64))
    }
}

/// The pill in the strip: what runs, for how long, and a button to pause it. It
/// ends at `end`, and leaves its title out when it would begin before `from`.
/// Returns where it begins.
pub fn pill(ui: &mut Ui, shell: &mut Shell, from: f32, end: f32, y: f32, small: bool) -> f32 {
    let Some(id) = shell.timer.task.clone() else { return end };
    let Some(task) = shell.ws.tasks.get(&id) else { return end };
    let t = theme();
    let runs = shell.timer.is_running();
    let name = named(&task.title).to_string();
    let title = Txt::new(name.as_str()).size(12.5).line(18.0).one_line().galley(ui, 140.0);
    let time = digits(clock(shell.timer.seconds(time::now())), 12.5, MEDIUM).galley(ui, 80.0);
    let least = 11.0 + 8.0 + 8.0 + time.size().x + 8.0 + 20.0 + 5.0;
    let words = title.size().x + 8.0;
    let small = small || end - least - words < from;
    let width = if small { least } else { least + words };
    let rect = Rect::from_min_size(pos2((end - width).round(), y - 14.0), vec2(width.round(), 28.0));
    let round = CornerRadius::same(14);
    ui.painter().rect(rect, round, t.canvas, Stroke::new(1.0, t.line_strong), StrokeKind::Outside);
    let response = ui.interact(rect, egui::Id::unique("timer"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Timer, {name}")));
    ui.painter().rect_filled(rect, round, touch(&response));
    let dot = pos2(rect.min.x + 15.0, y);
    if runs {
        ui.painter().circle_filled(dot, 4.0, t.text);
    } else {
        ui.painter().circle_stroke(dot, 3.25, Stroke::new(1.5, t.muted));
    }
    let mut x = rect.min.x + 27.0;
    if !small {
        ui.painter().galley(pos2(x, y - title.size().y / 2.0), title, t.text);
        x += words;
    }
    ui.painter().galley(pos2(x, y - time.size().y / 2.0), time, if runs { t.text } else { t.muted });
    focus_ring(ui, &response, rect, 14);
    if response.clicked() {
        shell.open(&Ref::new(RefKind::Task, id.clone()));
    }
    crate::kit::context(&response, 200.0, |ui| {
        if crate::kit::Item::new("Stop the timer").icon("stop").show(ui) {
            shell.run(Cmd::StopTimer);
        }
    });
    let place = Rect::from_center_size(pos2(rect.max.x - 15.0, y), Vec2::splat(20.0));
    let (icon, label, cmd) = shell.timer_button(&id);
    let button = ui.interact(place, egui::Id::unique("pause the timer"), Sense::click());
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    ui.painter().rect_filled(place, CornerRadius::same(10), t.picked);
    ui.painter().rect_filled(place, CornerRadius::same(10), touch(&button));
    icons::paint(ui.painter(), icon, place.center(), 11.0, t.muted, false);
    focus_ring(ui, &button, place, 10);
    if tooltip(button, label, "").clicked() {
        shell.run(cmd);
    }
    if runs {
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
    rect.min.x
}
