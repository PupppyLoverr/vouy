//! The earlier texts of a page: a list of them in the panel, and one of them to
//! read on the page, with what it changed.

use super::editor::{Earlier, Editor};
use crate::kit::{Btn, Txt, clock_text, row_ring, scroll, touch};
use crate::shell::Shell;
use crate::theme::theme;
use crate::views::settings::KEEP;
use core_model::history::{Author, Change, Version, diff};
use core_model::projects::Tint;
use core_model::{Id, time};
use eframe::egui;
use egui::{
    Color32, CornerRadius, EventFilter, Key, Modifiers, Rect, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use jiff::Timestamp;

/// An earlier text that is shown on the page.
pub struct Past {
    pub id: Id,
    pub at: Timestamp,
    pub text: std::sync::Arc<str>,
    pub editor: Editor,
}

impl Past {
    fn new(id: &Id, version: &Version, before: Option<&Version>) -> Self {
        let mut text = String::new();
        let mut changes = Vec::new();
        // The first text of all is there from the start, nothing in it is new.
        let old = if version.gap { &version.text } else { before.map_or(&version.text, |before| &before.text) };
        for piece in diff(old, &version.text) {
            let from = text.len();
            text.push_str(piece.text);
            if piece.change != Change::Same {
                changes.push((from..text.len(), piece.change));
            }
        }
        let mut editor = Editor::new(egui::Id::unique(("earlier text", id.as_str(), version.at)), &text);
        editor.earlier = Some(Earlier { changes, tint: tint_of(&version.by) });
        Self { id: id.clone(), at: version.at, text: version.text.clone(), editor }
    }
}

/// What a person did in the list.
pub enum Pick {
    Now,
    Show(Box<Past>),
    Restore,
}

/// The versions of the page that is open, read again when it changes.
#[derive(Default)]
pub struct Versions {
    of: Option<(Id, u64)>,
    all: Vec<Version>,
}

impl Versions {
    pub fn refresh(&mut self, shell: &Shell, id: &Id) {
        let key = (id.clone(), shell.ws.generation());
        if self.of.as_ref() != Some(&key) {
            self.all = shell.ws.pages.versions(id, &shell.ws.writer);
            self.of = Some(key);
        }
    }

    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, id: &Id, past: Option<&Past>) -> Option<Pick> {
        self.refresh(shell, id);
        let t = theme();
        let mut pick = None;
        let days = shell.config.history_days;
        let kept = KEEP.iter().find(|keep| keep.0 == days).map_or(format!("{days} days"), |keep| keep.1.into());
        let foot = format!("Versions stay on this computer. One is kept for each pause in the writing, for {kept}.");
        let foot = Txt::detail(foot).lines(4).galley(ui, ui.available_width());
        let room = ui.available_rect_before_wrap();
        let place = Rect::from_min_max(pos2(room.min.x, room.max.y - foot.size().y - 8.0), room.max);
        let response = ui.interact(place, ui.scope_id().with("versions stay"), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, foot.text()));
        ui.painter().galley(place.min, foot, t.faint);
        let body = room.with_max_y(place.min.y - 12.0);
        let mut body = ui.new_child(UiBuilder::new().id_salt("versions").max_rect(body));
        scroll(&mut body, ("versions", id.as_str()), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let chosen = past.map(|past| self.all.iter().position(|version| version.at == past.at));
            let at = chosen.map_or(0, |at| at.map_or(0, |at| at + 1));
            let mut go = None;
            let ids: Vec<egui::Id> = (0..=self.all.len()).map(|i| ui.scope_id().with(("version", i))).collect();
            let now = Line { when: "Now".into(), who: "You are writing".into(), dot: t.text };
            if row(ui, &ids, 0, at, &now, &mut go, |_| {}) {
                pick = Some(Pick::Now);
            }
            for (i, version) in self.all.iter().enumerate() {
                let line = Line {
                    when: moment(shell, version.at),
                    who: said(version, i + 1 == self.all.len()),
                    dot: dot_of(&version.by),
                };
                let clicked = row(ui, &ids, i + 1, at, &line, &mut go, |ui| {
                    if Btn::secondary("Restore this one").small().show(ui).clicked() {
                        pick = Some(Pick::Restore);
                    }
                    if Btn::plain("Copy").small().show(ui).clicked() {
                        ui.ctx().copy_text(version.text.to_string());
                        shell.toasts.info("Copied this version.");
                    }
                });
                if clicked {
                    pick = Some(Pick::Show(Box::new(Past::new(id, version, self.all.get(i + 1)))));
                }
            }
            if self.all.is_empty() {
                ui.add_space(8.0);
                Txt::detail("There are no earlier versions yet.").show(ui);
            }
            if let Some(go) = go {
                ui.memory_mut(|m| m.request_focus(ids[go]));
                pick = Some(match go {
                    0 => Pick::Now,
                    i => Pick::Show(Box::new(Past::new(id, &self.all[i - 1], self.all.get(i)))),
                });
            }
        });
        pick
    }
}

struct Line {
    when: String,
    who: String,
    dot: Color32,
}

/// One version. The chosen one has room for what can be done with it.
fn row(
    ui: &mut Ui,
    ids: &[egui::Id],
    i: usize,
    at: usize,
    line: &Line,
    go: &mut Option<usize>,
    tools: impl FnOnce(&mut Ui),
) -> bool {
    let t = theme();
    let on = i == at;
    let has_tools = on && i > 0;
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), if has_tools { 90.0 } else { 52.0 }));
    let rect = Rect::from_min_max(rect.min - vec2(8.0, 0.0), rect.max + vec2(4.0, 0.0));
    let sense = if on { Sense::click() } else { Sense::CLICK };
    let response = ui.interact(rect, ids[i], sense);
    response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, on, format!("{}, {}", line.when, line.who)));
    let fill = if has_tools { t.picked } else { touch(&response) };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    let left = rect.min.x + 10.0;
    let place = Rect::from_min_max(pos2(left, rect.min.y + 8.0), pos2(rect.max.x - 10.0, rect.min.y + 28.0));
    Txt::control(line.when.as_str()).paint_in(ui, place);
    let place = place.translate(vec2(14.0, 19.0)).with_max_x(rect.max.x - 10.0);
    ui.painter().circle_filled(pos2(left + 3.5, place.center().y), 3.5, line.dot);
    Txt::detail(line.who.as_str()).muted().paint_in(ui, place);
    row_ring(ui, &response, rect, 7);
    if response.has_focus() {
        let filter = EventFilter { vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(ids[i], filter));
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::ArrowDown) && i + 1 < ids.len() {
            *go = Some(i + 1);
        } else if pressed(Key::ArrowUp) && i > 0 {
            *go = Some(i - 1);
        }
    }
    if has_tools {
        let place = Rect::from_min_max(pos2(left, rect.min.y + 56.0), pos2(rect.max.x - 8.0, rect.max.y - 8.0));
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let mut child = ui.new_child(UiBuilder::new().id_salt("version tools").max_rect(place).layout(layout));
        child.spacing_mut().item_spacing.x = 4.0;
        tools(&mut child);
    }
    response.clicked()
}

fn tint_of(by: &Author) -> Tint {
    match by {
        Author::You => Tint::Green,
        Author::Agent(_) => Tint::Purple,
        Author::Outside => Tint::Neutral,
    }
}

fn dot_of(by: &Author) -> Color32 {
    let t = theme();
    if *by == Author::Outside { t.faint } else { t.tint(tint_of(by)).solid }
}

fn said(version: &Version, first: bool) -> String {
    if version.gap {
        return "Changed outside. The text before is not known.".into();
    }
    let who = match &version.by {
        Author::You => "You",
        Author::Agent(name) => name.as_str(),
        Author::Outside => "Another program",
    };
    match version.words {
        _ if first => format!("{who}, the first one"),
        0 => format!("{who}, small changes"),
        1 => format!("{who}, 1 word"),
        n => format!("{who}, {n} words"),
    }
}

/// "10:31", "Yesterday, 17:40", "Mon 16, 16:20" or "3 May, 09:12".
fn moment(shell: &Shell, at: Timestamp) -> String {
    let local = time::local(at);
    let (day, clock) = (local.date(), clock_text(local.time(), shell.config.twelve_hour));
    if day >= shell.today {
        clock
    } else if day == time::add_days(shell.today, -1) {
        format!("Yesterday, {clock}")
    } else if day >= time::add_days(shell.today, -6) {
        format!("{}, {clock}", day.strftime("%a %-d"))
    } else {
        format!("{}, {clock}", super::common::short_date(day, shell.today))
    }
}
