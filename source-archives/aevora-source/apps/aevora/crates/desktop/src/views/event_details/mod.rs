//! An event in the inspector.
//!
//! What a person changes is kept in a draft. The changes to an event that
//! happens once are stored at once. Those to a repeating event wait until the
//! person says which appearances they are for.

pub mod edit;
pub mod extras;
pub mod repeat;
pub mod rows;
pub mod scope;
#[cfg(test)]
mod tests;
pub mod zone;

use crate::files::{Ask, Pick};
use crate::kit::{self, Btn, IconBtn, Item, RING, Txt, menu, menu_line, right, tint_menu, toggle};
use crate::parts::{InPlace, PAUSE, named};
use crate::shell::Shell;
use crate::theme::theme;
use crate::views::calendar::entry::{host_of, link_of, open_link};
use core_model::calendar::{Event, Scope, When, ics, recur};
use core_model::{Id, Ref, RefKind, time};
use edit::{merge, nearest, same};
use eframe::egui;
use egui::{Align, Layout, ScrollArea, Sense, Ui, UiBuilder, vec2};
use jiff::civil::Date;

#[derive(Clone, Debug)]
struct Draft {
    id: Id,
    key: Date,
    /// Made just now. It goes away again when nothing is typed.
    fresh: bool,
    /// Did not repeat when this date was opened, so changes are for all of it.
    whole: bool,
    /// The appearance as it is stored, and as the person wants it.
    base: Event,
    edited: Event,
    /// The hours from before it became an event of whole days.
    hours: Option<When>,
    zone_open: bool,
    /// The text field that has the keyboard, and when something changed in it.
    typing: Option<egui::Id>,
    typed_at: f64,
}

impl Draft {
    fn new(shown: Event, key: Date) -> Self {
        Self {
            id: shown.id.clone(),
            key,
            fresh: false,
            whole: shown.repeats.is_none(),
            base: shown.clone(),
            edited: shown,
            hours: None,
            zone_open: false,
            typing: None,
            typed_at: 0.0,
        }
    }

    fn is_open(&self, shell: &Shell) -> bool {
        let peeked = shell.peek.as_ref().is_some_and(|p| p.id == self.id);
        peeked && (self.base.repeats.is_none() || shell.peek_day.is_none_or(|day| day == self.key))
    }

    fn is_blank(&self) -> bool {
        let e = &self.edited;
        let texts = [&e.title, &e.description, &e.location];
        texts.iter().all(|t| t.trim().is_empty()) && e.links.is_empty()
    }
}

fn slot() -> egui::Id {
    egui::Id::unique("event draft")
}

fn held(ctx: &egui::Context) -> Option<Draft> {
    ctx.data(|d| d.get_temp::<Draft>(slot()))
}

fn keep(ctx: &egui::Context, draft: Draft) {
    ctx.data_mut(|d| d.insert_temp(slot(), draft));
}

fn forget(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Draft>(slot()));
}

const TITLE: &str = "event title";

fn title_id() -> egui::Id {
    InPlace::id_of(TITLE)
}

/// Adds an event and opens it. The keyboard goes to its title when it has none.
pub fn begin(shell: &mut Shell, event: Event) {
    settle(shell, true);
    let key = event.when.first_date();
    let title = event.title.clone();
    let id = shell.ws.put("Add event", event);
    let Some(stored) = shell.ws.get::<Event>(&id).cloned() else { return };
    shell.peek = Some(Ref::new(RefKind::Event, id));
    shell.peek_day = Some(key);
    let ctx = shell.ctx.clone();
    keep(&ctx, Draft { fresh: true, ..Draft::new(stored, key) });
    if title.is_empty() {
        kit::focus(&ctx, title_id(), &title);
    }
}

/// Finishes the draft of an event that is not open any more, and shows the
/// question about repeating events. Runs on every frame.
pub fn overlay(shell: &mut Shell) {
    if held(&shell.ctx).is_some_and(|d| !d.is_open(shell)) {
        settle(shell, true);
    }
    let Some((id, key, edited)) = scope::show(shell) else { return };
    let Some(shown) = shell.ws.get::<Event>(&id).and_then(|e| recur::appearance(e, key)) else { return };
    settle(shell, true);
    shell.peek = Some(Ref::new(RefKind::Event, id));
    shell.peek_day = Some(key);
    keep(&shell.ctx.clone(), Draft { edited, ..Draft::new(shown, key) });
}

/// A change that was made elsewhere to the appearance at `key`, together with
/// what the inspector holds for it.
fn with_draft(ctx: &egui::Context, id: &Id, key: Date, edited: &Event) -> Event {
    match held(ctx).filter(|d| d.id == *id && d.key == key) {
        Some(draft) => merge(edited.clone(), &draft.base, &draft.edited),
        None => edited.clone(),
    }
}

/// Stores what is still open, without a question, before the app closes or
/// opens another folder.
pub fn leave(shell: &mut Shell) {
    scope::settle(shell);
    settle(shell, false);
}

/// Stores what was typed so far. Asks about an event that repeats, and
/// returns false then.
pub fn store(shell: &mut Shell) -> bool {
    let Some(draft) = held(&shell.ctx).filter(|d| !same(&d.base, &d.edited)) else { return true };
    if draft.whole {
        scope::apply(shell, &draft.id, draft.key, Scope::All, &draft.edited);
    } else {
        settle(shell, true);
    }
    draft.whole
}

fn settle(shell: &mut Shell, may_ask: bool) {
    let ctx = shell.ctx.clone();
    let Some(draft) = held(&ctx) else { return };
    forget(&ctx);
    if shell.ws.get::<Event>(&draft.id).is_none() {
        return;
    }
    if draft.fresh && draft.is_blank() {
        shell.ws.discard(&Ref::new(RefKind::Event, draft.id));
    } else if same(&draft.base, &draft.edited) {
    } else if draft.whole {
        scope::apply(shell, &draft.id, draft.key, Scope::All, &draft.edited);
    } else if may_ask {
        scope::ask_on_leaving(shell, &draft.id, draft.key, draft.edited);
    } else if let Some(least) = scope::choices(&draft.base, &draft.edited).first() {
        scope::apply(shell, &draft.id, draft.key, *least, &draft.edited);
    }
}

/// The draft for what is open, brought up to date with what is stored.
fn current(shell: &mut Shell, target: &Ref, fresh: bool) -> Option<Draft> {
    let ctx = shell.ctx.clone();
    if held(&ctx).is_some_and(|d| !d.is_open(shell)) {
        settle(shell, true);
    }
    let event = shell.ws.get::<Event>(&target.id)?;
    let key = nearest(event, shell.peek_day.unwrap_or(shell.today));
    let shown = recur::appearance(event, key).unwrap_or_else(|| event.clone());
    shell.peek_day = Some(key);
    let mut draft = held(&ctx).unwrap_or_else(|| Draft::new(shown.clone(), key));
    if draft.base != shown {
        draft.edited = merge(shown.clone(), &draft.base, &draft.edited);
        draft.base = shown;
    }
    draft.key = key;
    draft.whole |= event.repeats.is_none();
    if fresh {
        draft.fresh = true;
        kit::focus(&ctx, title_id(), &draft.edited.title);
    }
    Some(draft)
}

pub fn show(ui: &mut Ui, shell: &mut Shell, target: &Ref, fresh: bool) {
    let Some(mut draft) = current(shell, target, fresh) else { return };
    let mut area = ui.available_rect_before_wrap();
    let waits = !draft.whole && !same(&draft.base, &draft.edited);
    if waits {
        let foot = area.with_min_y(area.max.y - 44.0);
        area.max.y = foot.min.y;
        if footer(ui, shell, &draft, foot) {
            return forget(&shell.ctx);
        }
    }
    let before = draft.edited.clone();
    let mut body = ui.new_child(UiBuilder::new().id_salt(("event", target.id.as_str())).max_rect(area));
    body.set_clip_rect(area.expand2(vec2(14.0, 0.0)).intersect(ui.clip_rect()));
    ScrollArea::vertical().id_salt("event").auto_shrink(false).show(&mut body, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
        ui.add_space(RING.topf());
        fields(ui, shell, &mut draft);
        foot(ui, shell, &target.id, area.height());
    });
    // What is typed is stored after a rest, and when the keyboard goes elsewhere.
    let typing = ui.ctx().text_edit_focused().then(|| ui.memory(|m| m.focused())).flatten();
    let left = std::mem::replace(&mut draft.typing, typing) != typing;
    let now = ui.input(|i| i.time);
    if draft.edited != before {
        draft.typed_at = now;
    }
    let wait = draft.typed_at + PAUSE - now;
    let unsaved = draft.whole && !same(&draft.base, &draft.edited);
    if unsaved && typing.is_some() && !left && wait > 0.0 {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
    } else if unsaved {
        scope::apply(shell, &draft.id, draft.key, Scope::All, &draft.edited);
        draft.key = shell.peek_day.unwrap_or(draft.key);
        if !shell.ws.is_writable(RefKind::Event) {
            draft.edited = draft.base.clone();
        }
    }
    if held(&shell.ctx).is_none_or(|d| d.id == draft.id) {
        keep(&shell.ctx.clone(), draft);
    }
}

/// Returns true when the draft is done with.
fn footer(ui: &mut Ui, shell: &mut Shell, draft: &Draft, area: egui::Rect) -> bool {
    let layout = Layout::left_to_right(Align::Center);
    let mut foot = ui.new_child(UiBuilder::new().id_salt("event foot").max_rect(area).layout(layout));
    foot.painter().hline(area.x_range(), area.min.y, egui::Stroke::new(1.0, theme().line));
    Txt::new("Not saved yet").size(12.5).muted().one_line().show(&mut foot);
    let mut done = false;
    right(&mut foot, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let save = Btn::primary("Save").small().show(ui);
        menu(&save, 176.0, |ui| {
            for scope in scope::choices(&draft.base, &draft.edited) {
                if Item::new(scope::label(*scope)).show(ui) {
                    done = true;
                    if scope::apply(shell, &draft.id, draft.key, *scope, &draft.edited) {
                        shell.offer_undo(format!("Saved \"{}\"", named(&draft.edited.title)));
                    }
                }
            }
        });
        done |= Btn::plain("Discard").small().show(ui).clicked();
    });
    done
}

fn fields(ui: &mut Ui, shell: &mut Shell, draft: &mut Draft) {
    head(ui, shell, draft);
    ui.add_space(12.0);
    let offered = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        rows::starts(ui, shell, &mut draft.edited.when);
        rows::ends(ui, shell, &mut draft.edited.when);
        all_day(ui, shell, draft);
        repeat::chip(ui, &mut draft.edited);
        color(ui, draft);
        extras::project(ui, shell, &mut draft.edited.project);
        extras::reminders(ui, shell, &mut draft.edited);
        ui.add_space(4.0);
        zone::offer(ui, &draft.edited.when, draft.zone_open)
    });
    draft.zone_open |= offered.inner;
    repeat::show(ui, shell, &mut draft.edited);
    ui.add_space(8.0);
    extras::reminders_note(ui, &draft.edited);
    ui.add_space(8.0);
    place(ui, &mut draft.edited.location);
    if let Some(link) = link_of(&draft.edited) {
        rows::row(ui, "external", "", |ui, whole| {
            let left = whole.min.x + rows::OUT + rows::VALUES;
            let (button, _) = rows::value(ui, "open link", whole, left, "Open link", rows::Look::default());
            if button.on_hover_text(host_of(&link)).clicked() {
                open_link(shell, &link);
            }
        });
    }
    zone::show(ui, shell, &mut draft.edited.when, draft.zone_open);
    ui.add_space(12.0);
    InPlace::new("event notes", "Description", "Add a description", Txt::read_small("").soft())
        .lines(1)
        .show(ui, &mut draft.edited.description);
    let own = Ref::new(RefKind::Event, draft.id.clone());
    extras::links(ui, shell, &own, &mut draft.edited.links);
}

fn head(ui: &mut Ui, shell: &mut Shell, draft: &mut Draft) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 32.0);
            InPlace::new(TITLE, "Title", "Title", Txt::new("").size(17.0).line(24.0).semibold())
                .show(ui, &mut draft.edited.title);
        });
        let button = IconBtn::new("more", "More for this event").small().show(ui);
        menu(&button, 180.0, |ui| actions(ui, shell, draft));
    });
}

fn all_day(ui: &mut Ui, shell: &Shell, draft: &mut Draft) {
    let mut on = draft.edited.when.is_all_day();
    let words = rows::wide(ui, "All day") + 40.0;
    rows::chip(ui, "", "All day", words, true, |ui, whole| {
        let layout = Layout::left_to_right(Align::Center);
        let mut line = ui.new_child(UiBuilder::new().max_rect(whole.shrink2(vec2(10.0, 0.0))).layout(layout));
        line.spacing_mut().item_spacing.x = 8.0;
        Txt::new("All day").size(13.0).line(20.0).show(&mut line);
        if toggle(&mut line, &mut on, "All day").changed() {
            draft.set_all_day(shell, on);
        }
    });
}

/// A click anywhere on the line begins to write.
fn place(ui: &mut Ui, text: &mut String) {
    const PLACE: &str = "event place";
    let room = ui.available_rect_before_wrap();
    let slot = ui.painter().add(egui::Shape::Noop);
    let height = ui.scope_id().with("place height");
    let before = ui.data(|d| d.get_temp::<f32>(height)).unwrap_or(rows::ROW);
    let whole = egui::Rect::from_min_size(room.min, vec2(room.width(), before)).expand2(vec2(rows::OUT, 0.0));
    let line = ui.interact(whole, ui.scope_id().with("place"), Sense::CLICK);
    let over = line.contains_pointer();
    rows::tall(ui, "location", "Place", |ui| {
        ui.add_space(7.0);
        let look = Txt::new("").size(13.5).line(20.0);
        InPlace::new(PLACE, "Place", "Place or link", look).show(ui, text);
        ui.add_space(7.0);
    });
    let now = ui.cursor().min.y - room.min.y;
    ui.data_mut(|d| d.insert_temp(height, now));
    if over {
        ui.painter().set(slot, egui::Shape::rect_filled(whole, 7, theme().hover));
    }
    if line.clicked() {
        kit::focus(ui.ctx(), InPlace::id_of(PLACE), text);
    }
}

fn color(ui: &mut Ui, draft: &mut Draft) {
    let tint = draft.edited.color;
    let look = rows::Look { dot: Some(theme().tint(tint).solid), ..Default::default() };
    let button = rows::property(ui, "", "Color", tint.label(), look);
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Color: {}", tint.label())));
    if let Some(tint) = menu(&button, 190.0, |ui| tint_menu(ui, Some(tint))).flatten() {
        draft.edited.color = tint;
    }
}

/// When the event was last changed, at the bottom when there is room.
fn foot(ui: &mut Ui, shell: &Shell, id: &Id, height: f32) {
    let Some(event) = shell.ws.get::<Event>(id) else { return };
    let changed = event.updated > event.created;
    let at = time::local(if changed { event.updated } else { event.created });
    let day = time::friendly_date(at.date(), shell.today);
    let clock = kit::clock_text(at.time(), shell.config.twelve_hour);
    let day = if ["Today", "Tomorrow", "Yesterday"].contains(&day.as_str()) { day.to_lowercase() } else { day };
    let text = format!("{} {day}, {clock}", if changed { "Changed" } else { "Created" });
    let used = ui.min_rect().height();
    ui.add_space((height - used - 26.0).max(18.0));
    Txt::label(text).show(ui);
    ui.add_space(8.0);
}

fn actions(ui: &mut Ui, shell: &mut Shell, draft: &Draft) {
    if Item::new("Duplicate").icon("duplicate").show(ui) {
        duplicate(shell, &draft.id, draft.key);
    }
    if Item::new("Export as .ics").icon("export").show(ui) {
        export(shell, &draft.id);
    }
    menu_line(ui);
    if Item::new("Delete").icon("trash").danger().show(ui) {
        scope::delete(shell, &draft.id, Some(draft.key));
    }
}

impl Draft {
    fn set_all_day(&mut self, shell: &Shell, all_day: bool) {
        let when = &self.edited.when;
        self.edited.when = if all_day {
            self.hours = Some(when.clone());
            edit::whole_days(when)
        } else {
            let zone = time::zone_name(&time::local_zone());
            edit::timed(when, self.hours.take().as_ref(), shell.config.day_starts as i8 + 1, &zone)
        };
    }
}

// Things to do with an event

/// Makes a copy of one appearance, as an event that happens once.
pub fn duplicate(shell: &mut Shell, id: &Id, key: Date) {
    let Some(shown) = shell.ws.get::<Event>(id).and_then(|e| recur::appearance(e, key)) else { return };
    let new = Event::new(shown.title.clone(), shown.when.clone());
    let copy = Event { id: new.id, created: new.created, rev: 0, repeats: None, changes: Default::default(), ..shown };
    let title = copy.title.clone();
    begin(shell, copy);
    shell.offer_undo(format!("Duplicated \"{}\"", named(&title)));
}

/// Asks where to save an event, with all of its appearances.
pub fn export(shell: &mut Shell, id: &Id) {
    if let Some(event) = shell.ws.get::<Event>(id).cloned() {
        let name = if event.title.trim().is_empty() { "Event" } else { event.title.as_str() };
        let name = core_model::fsx::file_stem(name);
        save_file(shell, &name, "Export this event", vec![event]);
    }
}

pub fn export_all(shell: &mut Shell) {
    let events = shell.ws.events.items().to_vec();
    save_file(shell, "Calendar", "Export all events", events);
}

fn save_file(shell: &mut Shell, name: &str, title: &str, events: Vec<Event>) {
    let ask =
        Ask { pick: Pick::Save, title: title.into(), types: Some(("Calendar", &["ics"])), name: format!("{name}.ics") };
    let ctx = shell.ctx.clone();
    shell.files.ask(&ctx, ask, move |shell, paths| {
        let Some(path) = paths.first() else { return };
        match std::fs::write(path, ics::export(&events)) {
            Ok(()) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                shell.toasts.info(format!("Saved \"{name}\"."));
            }
            Err(error) => shell.toasts.error(format!("Could not save the file: {error}")),
        }
    });
}
