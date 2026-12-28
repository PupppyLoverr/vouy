use super::{task_ref, title};
use crate::icons;
use crate::kit::{IconBtn, Item, Txt, clock_text, context, focus_ring, popover, short_day, touch};
use crate::parts::{finder, named, shy};
use crate::route::icon_of;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::calendar::{Event, When};
use core_model::tasks::Task;
use core_model::{Ref, RefKind, time};
use eframe::egui;
use egui::{Color32, CornerRadius, CursorIcon, Rect, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2};

const ROW: f32 = 30.0;
/// How far a row goes past its words at both sides.
const BLEED: f32 = 8.0;

#[derive(PartialEq)]
enum Act {
    None,
    Open,
    Remove,
}

/// What a task leads to, and what leads to it.
pub fn show(ui: &mut Ui, shell: &mut Shell, task: &Task) {
    let me = task_ref(&task.id);
    title(ui, "Linked", "");
    let mut removed = None;
    for (i, link) in task.links.iter().enumerate() {
        match row(ui, shell, "link", link, &note(shell, link), true) {
            Act::Open => open(shell, link),
            Act::Remove => removed = Some(i),
            Act::None => {}
        }
    }
    if let Some(origin) = &task.origin
        && shell.ws.boards.summary(&origin.canvas).is_some()
    {
        let target = Ref::new(RefKind::Canvas, origin.canvas.clone());
        if row(ui, shell, "origin", &target, "made from here", false) == Act::Open {
            shell.run(Cmd::OpenNode(origin.canvas.clone(), origin.node.clone()));
        }
    }
    let from: Vec<Ref> = shell.ws.linked_from(&me).into_iter().filter(|r| !task.links.contains(r)).collect();
    for link in &from {
        let note = match link.kind {
            RefKind::Event => note(shell, link),
            _ => "links here".into(),
        };
        if row(ui, shell, "from", link, &note, false) == Act::Open {
            open(shell, link);
        }
    }
    let added = add(ui, shell, &me, &task.links);
    if removed.is_some() || added.is_some() {
        shell.ws.change::<Task>("Change the links", &task.id, |t| {
            if let Some(i) = removed.filter(|i| *i < t.links.len()) {
                t.links.remove(i);
            }
            t.links.extend(added);
        });
    }
}

fn open(shell: &mut Shell, target: &Ref) {
    shell.peek_day = None;
    shell.open(target);
}

/// What stands at the end of a row: when it is, or what kind of thing it is.
fn note(shell: &Shell, target: &Ref) -> String {
    let when = match target.kind {
        RefKind::Event => shell.ws.events.get(&target.id).map(|event: &Event| match &event.when {
            When::Day { first, .. } => short_day(*first, shell.today),
            timed => timed.span(&time::local_zone()).map_or(String::new(), |(start, _)| {
                let clock = clock_text(start.time(), shell.config.twelve_hour);
                format!("{} {clock}", short_day(start.date(), shell.today))
            }),
        }),
        RefKind::Task => shell.ws.tasks.get(&target.id).and_then(|task| match task.is_done() {
            true => Some("done".into()),
            false => task.day().map(|day| short_day(day, shell.today)),
        }),
        _ => None,
    };
    when.unwrap_or_else(|| target.kind.label().to_lowercase())
}

/// The icon of a thing, in its color when it has one.
fn sign(shell: &Shell, target: &Ref) -> (String, Color32) {
    let t = theme();
    let known = |name: &str| crate::kit::ICONS.contains(&name).then(|| name.to_string());
    let plain = || (icon_of(target.kind).to_string(), t.muted);
    match target.kind {
        RefKind::Note | RefKind::Document => match shell.ws.pages.get(&target.id).and_then(|page| page.icon()) {
            Some((name, tint)) => (known(name).unwrap_or(plain().0), tint.map_or(t.muted, |tint| t.tint(tint).solid)),
            None => plain(),
        },
        RefKind::Project => match shell.ws.projects.get(&target.id) {
            Some(project) => (plain().0, t.tint(project.color).solid),
            None => plain(),
        },
        _ => plain(),
    }
}

/// A line that opens something. With `can_go` a cross takes the place of the
/// note under the pointer.
fn row(ui: &mut Ui, shell: &Shell, part: &str, target: &Ref, note: &str, can_go: bool) -> Act {
    let t = theme();
    let title = shell.name_of(target);
    let label = title.as_deref().map_or("No longer there", named);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let ground = rect.expand2(vec2(BLEED, 0.0));
    let response = ui.interact(ground, ui.scope_id().with((part, target.id.as_str())), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, label));
    ui.painter().rect_filled(ground, CornerRadius::same(6), touch(&response));
    focus_ring(ui, &response, ground, 6);
    let (icon, color) = sign(shell, target);
    icons::paint(ui.painter(), &icon, pos2(rect.min.x + 8.0, rect.center().y), 16.0, color, false);
    let over = ui.rect_contains_pointer(ground) || response.has_focus();
    let mut act = Act::None;
    let mut end = rect.max.x;
    let mut hides = false;
    if can_go {
        let place = Rect::from_center_size(pos2(rect.max.x - 8.0, rect.center().y), vec2(24.0, 24.0));
        let salt = (part, target.id.as_str(), "remove");
        let mut tools = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(place));
        let cross = shy(&mut tools, over, IconBtn::new("close", "Remove the link").sized(24.0, 13.0));
        if cross.clicked() {
            return Act::Remove;
        }
        hides = over || cross.has_focus();
        context(&response, 200.0, |ui| {
            if Item::new("Remove the link").icon("close").show(ui) {
                act = Act::Remove;
            }
        });
    }
    if hides {
        end -= 24.0;
    } else {
        let note = Txt::detail(note).even().galley(ui, 110.0);
        end -= note.size().x;
        ui.painter().galley(pos2(end, rect.center().y - note.size().y / 2.0), note, t.faint);
        end -= 10.0;
    }
    let room = Rect::from_min_max(pos2(rect.min.x + 24.0, rect.min.y), pos2(end, rect.max.y));
    let text = Txt::new(label);
    if title.as_ref().is_some_and(|t| !t.trim().is_empty()) { text } else { text.faint() }.paint_in(ui, room);
    if title.is_some() && response.on_hover_cursor(CursorIcon::PointingHand).clicked() { Act::Open } else { act }
}

/// The last line, which finds something to link.
fn add(ui: &mut Ui, shell: &Shell, of: &Ref, links: &[Ref]) -> Option<Ref> {
    let t = theme();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let ground = rect.expand2(vec2(BLEED, 0.0));
    let response = ui.interact(ground, ui.scope_id().with("add a link"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Link something"));
    ui.painter().rect_filled(ground, CornerRadius::same(6), touch(&response));
    focus_ring(ui, &response, ground, 6);
    icons::paint(ui.painter(), "link", pos2(rect.min.x + 8.0, rect.center().y), 15.0, t.faint, false);
    Txt::new("Link something").faint().paint_in(ui, rect.with_min_x(rect.min.x + 24.0));
    popover(&response, 250.0, |ui| finder(ui, shell, "Find something to link", |r| r != of && !links.contains(r)))
        .flatten()
}
