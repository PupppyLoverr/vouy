use crate::icons;
use crate::kit::{IconBtn, Item, MENU_ROW, Txt, menu_field, menu_line, menu_scroll};
use crate::route::icon_of;
use crate::shell::Shell;
use crate::theme::theme;
use core_model::projects::Tint;
use core_model::search::{self, Hit};
use core_model::tasks::{Priority, has_tag, is_tag};
use core_model::{Id, Ref};
use eframe::egui;
use egui::{CornerRadius, Key, Modifiers, Response, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use std::collections::HashMap;
use std::sync::Arc;

const HITS: usize = 7;

/// The priorities as lines of a menu.
pub fn priority_items(ui: &mut Ui, now: Option<Priority>) -> Option<Priority> {
    let mut chosen = None;
    for (priority, key) in [(Priority::High, "1"), (Priority::Medium, "2"), (Priority::Low, "3"), (Priority::None, "0")]
    {
        let label = if priority == Priority::None { "No priority" } else { priority.label() };
        let look = |tint| theme().tint(tint).solid;
        let item = match priority {
            Priority::High => Item::new(label).icon("flag").tinted(look(Tint::Red), true),
            Priority::Medium => Item::new(label).icon("flag").tinted(look(Tint::Yellow), true),
            Priority::Low => Item::new(label).icon("flag").tinted(look(Tint::Blue), true),
            Priority::None => Item::new(label).icon("minus"),
        };
        let item = item.keys(key).checked(now == Some(priority));
        if item.show(ui) {
            chosen = Some(priority);
        }
    }
    chosen
}

/// The open projects as lines of a menu, with a field when there are many.
/// `now` is the project that is checked, if there is one answer.
pub fn project_items(ui: &mut Ui, shell: &Shell, now: Option<Option<&Id>>) -> Option<Option<Id>> {
    let mut list: Vec<_> = shell.ws.projects.items().iter().filter(|p| !p.archived).collect();
    list.sort_by_key(|p| p.name.to_lowercase());
    let mut chosen = None;
    if list.len() > 8 {
        let (text, field) = filter(ui, "Find a project");
        let wanted = text.trim().to_lowercase();
        list.retain(|p| p.name.to_lowercase().contains(&wanted));
        if crate::kit::submitted(ui, &field)
            && !wanted.is_empty()
            && let Some(first) = list.first()
        {
            chosen = Some(Some(first.id.clone()));
            ui.close();
        }
        ui.add_space(4.0);
    }
    menu_scroll(ui, MENU_ROW * 9.5, |ui| {
        for project in &list {
            let checked = now == Some(Some(&project.id));
            let dot = theme().tint(project.color).solid;
            if Item::new(named(&project.name)).dot(dot).checked(checked).show(ui) {
                chosen = Some(Some(project.id.clone()));
            }
        }
    });
    if list.is_empty() {
        quiet(ui, "No project matches.");
    }
    if now != Some(None) {
        menu_line(ui);
        if Item::new("No project").icon("close").show(ui) {
            chosen = Some(None);
        }
    }
    chosen
}

/// The text of a small field in a menu. It is empty each time the menu opens.
fn filter(ui: &mut Ui, hint: &str) -> (String, Response) {
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with("filter");
    let pass = ctx.cumulative_pass_nr();
    let (mut text, last) = ctx.data(|d| d.get_temp::<(String, u64)>(id)).unwrap_or_default();
    let opened = last + 1 < pass;
    if opened {
        text.clear();
    }
    let response = menu_field(ui, id.with("field"), hint, &mut text);
    ctx.data_mut(|d| d.insert_temp(id, (text.clone(), pass)));
    (text, response)
}

/// What to call something that may have no title yet.
pub fn named(title: &str) -> &str {
    if title.trim().is_empty() { "Untitled" } else { title }
}

fn quiet(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(MENU_ROW);
        ui.add_space(4.0);
        Txt::new(text).size(12.5).muted().one_line().show(ui);
    });
}

type Found = (String, u64, Arc<Vec<Hit>>);

/// A field and what matches it, to choose one thing by its name. Goes into a
/// `popover`, which closes when something is chosen.
pub fn finder(ui: &mut Ui, shell: &Shell, hint: &str, allow: impl Fn(&Ref) -> bool) -> Option<Ref> {
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with("finder");
    let (up, down) = ctx
        .input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown)));
    let (text, field) = filter(ui, hint);
    let generation = shell.ws.generation();
    let saved = ctx.data(|d| d.get_temp::<Found>(id)).filter(|(t, g, _)| (t, *g) == (&text, generation));
    let fresh = saved.is_none();
    let hits = saved.map_or_else(
        || {
            let all = search::titles(&shell.ws, text.trim(), usize::MAX);
            Arc::new(all.into_iter().filter(|h| allow(&h.target)).take(HITS).collect::<Vec<_>>())
        },
        |(_, _, hits)| hits,
    );
    ctx.data_mut(|d| d.insert_temp(id, (text.clone(), generation, hits.clone())));
    let at_id = id.with("at");
    let mut at = if fresh { 0 } else { ctx.data(|d| d.get_temp::<usize>(at_id)).unwrap_or(0) };
    at = if down { at + 1 } else { at.saturating_sub(usize::from(up)) };
    at = at.min(hits.len().saturating_sub(1));
    ui.add_space(6.0);
    let mut chosen = None;
    for (i, hit) in hits.iter().enumerate() {
        let response = hit_row(ui, shell, hit, i == at);
        if response.hovered() && ctx.input(|i| i.pointer.is_moving()) {
            at = i;
        }
        if response.clicked() {
            chosen = Some(hit.target.clone());
        }
    }
    if hits.is_empty() {
        quiet(ui, if text.trim().is_empty() { "There is nothing to choose yet." } else { "Nothing matches." });
    }
    ctx.data_mut(|d| d.insert_temp(at_id, at));
    if crate::kit::submitted(ui, &field) {
        chosen = hits.get(at).map(|h| h.target.clone());
    }
    if chosen.is_some() {
        ui.close();
    }
    chosen
}

fn hit_row(ui: &mut Ui, shell: &Shell, hit: &Hit, on: bool) -> Response {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), MENU_ROW), Sense::click());
    let (name, marks) = shell.shown(hit);
    let title = named(&name);
    response.widget_info(|| WidgetInfo::labeled(Role::MenuItem, true, title));
    if on || response.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(9), t.chosen);
    }
    let ink = if on { t.text } else { t.soft };
    icons::paint(
        ui.painter(),
        icon_of(hit.target.kind),
        pos2(rect.min.x + 17.0, rect.center().y),
        15.0,
        t.muted,
        false,
    );
    let room = egui::Rect::from_min_max(pos2(rect.min.x + 34.0, rect.min.y), pos2(rect.max.x - 8.0, rect.max.y));
    let marks = if name.trim().is_empty() { &[][..] } else { &marks };
    Txt::new(title).color(ink).marks(marks).paint_in(ui, room);
    response
}

/// A tool of a row that only shows while the pointer or the keyboard is there.
pub fn shy(ui: &mut Ui, show: bool, button: IconBtn<'_>) -> Response {
    ui.scope(|ui| {
        let focused = ui.memory(|m| m.focused()) == Some(ui.next_auto_id());
        if !show && !focused {
            ui.set_opacity(0.0);
        }
        button.show(ui)
    })
    .inner
}

/// Lets rows reach `by` points past the sides, so that their text stays in
/// line with what is around them.
pub fn outdent<R>(ui: &mut Ui, by: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let mut child = ui.new_child(UiBuilder::new().id_salt("outdent").max_rect(room.expand2(vec2(by, 0.0))));
    let out = add(&mut child);
    let used = egui::Rect::from_min_max(room.min, pos2(room.max.x, child.min_rect().max.y.max(room.min.y)));
    ui.advance_cursor_after_rect(used);
    out
}

/// The tags of all tasks that are not done, with how many tasks have them.
pub fn task_tags(shell: &Shell) -> Vec<(String, usize)> {
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    for task in shell.ws.tasks.items().iter().filter(|t| !t.is_done()) {
        for tag in &task.tags {
            counts.entry(tag.to_lowercase()).or_insert_with(|| (tag.clone(), 0)).1 += 1;
        }
    }
    let mut out: Vec<_> = counts.into_values().collect();
    out.sort_by_key(|(tag, _)| tag.to_lowercase());
    out
}

/// Reads tags the way people type them: `#one, two`.
pub fn read_tags(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tag in text.split([' ', ',', ';']).map(|word| word.trim_start_matches('#')) {
        if is_tag(tag) && !has_tag(&out, tag) {
            out.push(tag.to_string());
        }
    }
    out
}

/// What a tag menu holds: a field, and the tags there are already.
pub fn tag_menu(ui: &mut Ui, shell: &Shell, tags: &mut Vec<String>) {
    let id = ui.scope_id().with("typed tag");
    let (text, field) = filter(ui, "Add a tag");
    let read = read_tags(&text);
    if crate::kit::submitted(ui, &field) {
        if read.is_empty() {
            if text.trim().is_empty() {
                ui.close();
            }
        } else {
            for tag in read {
                if !has_tag(tags, &tag) {
                    tags.push(tag);
                }
            }
            let (filter_id, pass) = (ui.scope_id().with("filter"), ui.ctx().cumulative_pass_nr());
            ui.ctx().data_mut(|d| d.insert_temp(filter_id, (String::new(), pass)));
        }
        field.request_focus();
    }
    ui.add_space(4.0);
    let wanted = text.trim().trim_start_matches('#').to_lowercase();
    let known: Vec<String> = task_tags(shell)
        .into_iter()
        .map(|(tag, _)| tag)
        .filter(|tag| !has_tag(tags, tag) && tag.to_lowercase().contains(&wanted))
        .take(6)
        .collect();
    if !wanted.is_empty() && read_tags(&text).is_empty() {
        quiet(ui, "Use letters, digits, -, _ and /.");
    }
    ui.push_id(id, |ui| {
        for tag in known {
            if Item::new(&format!("#{tag}")).show(ui) {
                tags.push(tag);
            }
        }
    });
}
