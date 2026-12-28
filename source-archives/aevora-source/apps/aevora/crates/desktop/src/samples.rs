//! A small example that shows how things fit together, and goes away whole.

use crate::kit::{Btn, Txt, right};
use crate::shell::{Cmd, Shell};
use core_model::calendar::{Event, When};
use core_model::canvas::{Draft, Edge, End, Info, Kind, Node, mind};
use core_model::clock::Kept;
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::tasks::{Priority, State, Subtask, Task};
use core_model::workspace::Stored;
use core_model::{Actor, Id, Ref, RefKind, Workspace, time};
use eframe::egui;
use egui::{Align, Layout, vec2};
use jiff::civil::{Date, Time};

const TAG: &str = "sample";
/// Where the workspace remembers what belongs to the example.
const STATE: &str = "samples";

const BEDS: &str = "\
Three beds along the south wall. The long one gets sun from ten until four, the two short ones only in the morning.

- Long bed: tomatoes, beans, corn
- Left bed: potatoes, onions
- Right bed: salad, radishes, herbs

What goes in first is in [[Sample: Seed list]].
";

const SEEDS: &str = "\
- [x] Beans, saved from last year
- [ ] Seed potatoes, 3 kg
- [ ] Two kinds of tomatoes
- [ ] Parsley and chives

The places are in [[Sample: Bed layout]], the dates in [[Sample: Planting guide]].
";

const GUIDE: &str = "\
## Before the last frost

Potatoes and onions can go into the ground from the end of March. Cover them on cold nights.

| What | Sow | Harvest |
| --- | --- | --- |
| Potatoes | End of March | July |
| Onions | April | August |
| Beans | Middle of May | August |
| Tomatoes | Inside in March, outside in May | September |

## After the last frost

Tomatoes and beans wait until the nights stay above ten degrees.

> Water in the morning, close to the ground, and not every day.
";

const DAY: &str = "\
Measured the south wall, 6.20 m from the gate to the corner. The sun was on it until four.

Mira has room for the tomatoes in her greenhouse. The new places are in [[Sample: Bed layout]].
";

const MAP: &str = "\
# Garden
- Beds
  - Long bed
  - Left bed
  - Right bed
- Water
  - Drip hoses
  - Rain barrel
- Seeds
  - Order
  - Saved from last year
- Helpers
  - Mira
  - Neighbours
";

/// Whether something of the example is still in the workspace.
pub fn present(ws: &Workspace) -> bool {
    noted(ws).iter().any(|item| ws.title_of(item).is_some())
}

fn noted(ws: &Workspace) -> Vec<Ref> {
    ws.state(STATE).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

/// Puts the example into the workspace, unless it is there already. Returns
/// its project.
pub fn add(ws: &mut Workspace) -> Option<Ref> {
    if present(ws) {
        return None;
    }
    let today = time::today();
    let project = plan(today);
    let home = project.id.clone();
    let mut items = vec![project.wrap()];
    items.extend(tasks(&home, today).into_iter().map(Stored::wrap));
    items.extend(events(&home, today).into_iter().map(Stored::wrap));
    let mut made: Vec<Ref> = items.iter().map(|item| item.reference()).collect();
    ws.put_all("Add sample tasks, events and project", items);

    let beds = page(ws, Shelf::Notes, "Sample: Bed layout", BEDS, "table green", &home);
    made.push(beds.clone());
    made.push(page(ws, Shelf::Notes, "Sample: Seed list", SEEDS, "check orange", &home));
    made.push(page(ws, Shelf::Documents, "Sample: Planting guide", GUIDE, "calendar blue", &home));
    let yesterday = time::add_days(today, -1);
    if ws.pages.journal(yesterday).is_none() {
        let id = ws.pages.create_journal(yesterday, DAY);
        ws.pages.edit(&id, |page| page.tags = vec![TAG.into()]);
        made.push(Ref::new(RefKind::Note, id));
    }
    made.push(map(ws, &beds, &home));
    // The project goes last, so that its tasks are gone before it is.
    made.rotate_left(1);
    // An earlier example can still come back from the trash.
    made.extend(noted(ws).into_iter().filter(|old| ws.trash.entries().iter().any(|e| e.item == old.id)));
    if let Ok(value) = serde_json::to_value(&made) {
        ws.set_state(STATE, value);
    }
    Some(Ref::new(RefKind::Project, home))
}

/// Moves the example to the trash, also what was edited since, and nothing
/// else. Returns how many things that were.
pub fn remove(ws: &mut Workspace) -> usize {
    let there: Vec<Ref> = noted(ws).into_iter().filter(|item| ws.title_of(item).is_some()).collect();
    if there.is_empty() { 0 } else { ws.remove(&there) }
}

fn plan(today: Date) -> Project {
    let mut project = Project::new("Sample: Garden plan", Tint::Green);
    project.description = "A vegetable garden behind the house, ready to plant in spring.".into();
    project.icon = Kept::Set("flag".into());
    project.target = Kept::Set(time::add_days(today, 21));
    project
}

fn tasks(project: &Id, today: Date) -> Vec<Task> {
    let task = |title: &str, days: Option<i64>, priority| Task {
        due: days.map(|n| time::add_days(today, n)),
        priority,
        tags: vec![TAG.into()],
        project: Some(project.clone()),
        ..Task::new(title)
    };
    let mut beds = task("Draw the beds to scale", Some(0), Priority::Medium);
    beds.subtasks = ["Measure the wall", "Mark the paths", "Write down where the sun is"].map(Subtask::new).to_vec();
    beds.subtasks[0].done = true;
    beds.plan(Some(today), Some(Time::constant(10, 0, 0, 0)));
    beds.set_minutes(Some(90));
    beds.add_spent(25);
    beds.set_state(State::Doing);
    let mut order = task("Order seed potatoes", Some(1), Priority::High);
    order.plan(Some(time::add_days(today, 1)), Some(Time::constant(14, 0, 0, 0)));
    order.set_minutes(Some(30));
    let mut ask = task("Ask Mira about the greenhouse", None, Priority::None);
    ask.plan_evening(time::add_days(today, 3));
    ask.set_minutes(Some(20));
    let mut hoses = task("Compare drip hoses", None, Priority::Low);
    hoses.set_state(State::Waiting);
    let mut cleared = task("Clear the old beds", None, Priority::None);
    cleared.done = Some(time::now());
    vec![beds, order, ask, hoses, cleared]
}

fn events(project: &Id, today: Date) -> Vec<Event> {
    let zone = time::zone_name(&time::local_zone());
    let hours = |days, from: (i8, i8), to: (i8, i8)| {
        let day = time::add_days(today, days);
        When::Time { start: day.at(from.0, from.1, 0, 0), end: day.at(to.0, to.1, 0, 0), zone: zone.clone() }
    };
    let whole = time::add_days(today, 4);
    let event = |title: &str, when, place: &str, color| Event {
        description: "Part of the sample content.".into(),
        location: place.into(),
        color,
        project: Some(project.clone()),
        ..Event::new(title, when)
    };
    vec![
        event("Call with the nursery", hours(0, (16, 30), (17, 0)), "", Tint::Blue),
        event("Planting workshop", hours(1, (10, 0), (12, 0)), "Community garden", Tint::Orange),
        event("Seed swap", When::Day { first: whole, last: whole }, "Library", Tint::Green),
    ]
}

fn page(ws: &mut Workspace, shelf: Shelf, title: &str, body: &str, icon: &str, project: &Id) -> Ref {
    let id = ws.pages.create(shelf, "", title, body);
    ws.pages.edit(&id, |page| {
        page.tags = vec![TAG.into()];
        page.icon = Some(icon.into());
        page.project = Some(project.clone());
    });
    Ref::new(shelf.kind(), id)
}

fn map(ws: &mut Workspace, note: &Ref, project: &Id) -> Ref {
    let mut info = Info::new("Sample: Garden map");
    info.description = "A mind map of the plan, with loose thoughts around it.".into();
    info.tags = vec![TAG.into()];
    info.project = Some(project.clone());
    let id = ws.boards.create(info);
    let title = ws.title_of(note).unwrap_or_default();
    if let Ok(board) = ws.boards.open(&id, &mut ws.notices) {
        let mut draft = board.edit(Actor::Human, "Add sample content");
        draw(&mut draft, note, title);
        if let Err(problem) = draft.commit() {
            ws.notices.push(core_model::store::Notice::error(problem.to_string()));
        }
    }
    ws.boards.close(&id, &ws.writer);
    Ref::new(RefKind::Canvas, id)
}

fn draw(draft: &mut Draft<'_>, note: &Ref, title: String) {
    mind::from_outline(draft, MAP, 0.0, 0.0);
    let below = draft.nodes().map(|n| n.y + n.h).fold(0.0, f64::max) + 90.0;
    let sticky = |text: &str, x: f64, tint| {
        Node::new(Kind::Sticky { text: text.into() }, x, below).sized(180.0, 150.0).tinted(tint)
    };
    draft.put(sticky("Is the old pump still working?", -420.0, Tint::Yellow));
    draft.put(sticky("Beans climb up the corn, so plant them side by side", -210.0, Tint::Green));
    let sun = draft.put(sticky("South wall: sun from ten until four", 0.0, Tint::Orange));
    let link = Kind::Item { target: note.clone(), title };
    let page = draft.put(Node::new(link, 270.0, below + 20.0));
    draft.put_edge(Edge::new(End::on(sun), End::on(page)));
}

/// Says that the example is there and takes it away. Shows nothing otherwise.
pub fn line(ui: &mut egui::Ui, shell: &mut Shell) {
    if !present(&shell.ws) {
        return;
    }
    let size = vec2(ui.available_width(), 30.0);
    let mut pressed = false;
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(size.y);
        ui.add_space(8.0);
        right(ui, |ui| {
            pressed = Btn::plain("Remove it").small().show(ui).clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                Txt::new("The garden plan is sample content.").size(12.5).faint().one_line().show(ui);
            });
        });
    });
    if pressed {
        take_away(shell);
    }
}

/// Adds the example and shows the way to it.
pub fn bring(shell: &mut Shell) {
    if let Some(project) = add(&mut shell.ws) {
        shell.toasts.offer("The garden plan is added", "Open", Cmd::Open(project));
    }
}

/// Removes the example and offers to bring it back.
pub fn take_away(shell: &mut Shell) {
    if remove(&mut shell.ws) > 0 {
        shell.offer_undo("Sample content moved to the trash");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::fsx::scratch;
    use core_model::store::Writer;
    use std::path::Path;

    fn open(dir: &Path) -> Workspace {
        Workspace::open(dir, Writer::inline()).unwrap()
    }

    /// Everything in the workspace with its content, in a fixed order.
    fn everything(ws: &mut Workspace) -> Vec<String> {
        let ids: Vec<Id> = ws.pages.iter().map(|p| p.id.clone()).collect();
        let mut out: Vec<String> = Vec::new();
        for id in ids {
            let body = ws.pages.body(&id).unwrap();
            let page = ws.pages.get(&id).unwrap();
            out.push(format!("{id} {:?} {} {:?} {:?} {body}", page.shelf, page.title, page.tags, page.project));
        }
        out.extend(ws.tasks.items().iter().map(|t| format!("{} {} {:?} {:?}", t.id, t.title, t.project, t.due)));
        out.extend(ws.events.items().iter().map(|e| format!("{} {} {:?} {:?}", e.id, e.title, e.project, e.when)));
        out.extend(ws.projects.items().iter().map(|p| format!("{} {} {}", p.id, p.name, p.description)));
        out.extend(ws.boards.list().iter().map(|b| format!("{} {} {}", b.info.id, b.info.title, b.objects)));
        out.sort();
        out
    }

    fn own_things(ws: &mut Workspace) -> Id {
        let project = ws.put("Add", Project::new("House", Tint::Blue));
        ws.put("Add", Task { project: Some(project), tags: vec![TAG.into()], ..Task::new("Fix the door") });
        ws.boards.create(Info::new("Rooms"));
        let body = "See [[Sample: Bed layout]] and #sample\n";
        ws.pages.create(Shelf::Notes, "", "Mine", body)
    }

    #[test]
    fn an_earlier_example_from_the_trash_can_be_removed_too() {
        let mut ws = open(&scratch("samples-twice"));
        add(&mut ws);
        assert!(add(&mut ws).is_none(), "it is there already");
        remove(&mut ws);
        add(&mut ws);
        remove(&mut ws);
        let entries: Vec<Id> = ws.trash.entries().iter().map(|e| e.id.clone()).collect();
        assert_eq!(entries.len(), 28);
        entries.iter().for_each(|entry| assert!(ws.restore(entry).is_some()));
        assert_eq!(remove(&mut ws), 28);
        assert!(crate::welcome::is_empty(&ws));
    }

    #[test]
    fn the_example_is_complete_and_linked() {
        let mut ws = open(&scratch("samples-add"));
        add(&mut ws);
        assert!(present(&ws) && ws.notices.is_empty(), "{:?}", ws.notices);
        assert_eq!((ws.projects.items().len(), ws.tasks.items().len(), ws.events.items().len()), (1, 5, 3));
        assert_eq!((ws.pages.shelf(Shelf::Notes).len(), ws.pages.shelf(Shelf::Documents).len()), (3, 1));
        assert_eq!(ws.pages.journal_days().len(), 1);
        for page in ws.pages.iter() {
            let is_found = page.journal.is_some() || !ws.pages.backlinks(&page.id).is_empty();
            assert!(is_found, "nothing links to {}", page.title);
            assert!(ws.pages.outgoing(&page.id).1.is_empty(), "{} has a dead link", page.title);
        }
        let canvas = ws.boards.list()[0].info.id.clone();
        let board = ws.boards.open(&canvas, &mut Vec::new()).unwrap();
        assert!(board.nodes().filter(|n| n.is_topic()).count() > 10);
        assert_eq!((board.hidden().len(), board.edges().count()), (0, 1));
        let rects: Vec<_> = board.nodes().map(|n| (n.title(), n.rect())).collect();
        for (i, (name, a)) in rects.iter().enumerate() {
            for (other, b) in &rects[i + 1..] {
                let apart = a.x1 <= b.x0 || b.x1 <= a.x0 || a.y1 <= b.y0 || b.y1 <= a.y0;
                assert!(apart, "{name} lies on {other}");
            }
        }
        let before = everything(&mut ws);
        add(&mut ws);
        assert_eq!(everything(&mut ws), before, "adding twice changes nothing");
    }

    #[test]
    fn removing_the_example_leaves_the_workspace_as_it_was() {
        let dir = scratch("samples-remove");
        let mut ws = open(&dir);
        let mine = own_things(&mut ws);
        let before = everything(&mut ws);
        add(&mut ws);
        drop(ws);

        let mut ws = open(&dir);
        assert!(present(&ws));
        for item in noted(&ws) {
            match item.kind {
                RefKind::Task => {
                    ws.change::<Task>("Edit", &item.id, |t| (t.title, t.tags) = ("New".into(), vec![]));
                }
                RefKind::Event => {
                    ws.change::<Event>("Edit", &item.id, |e| e.title = "Moved".into());
                }
                RefKind::Project => {
                    ws.change::<Project>("Edit", &item.id, |p| p.name = "Mine now".into());
                }
                RefKind::Canvas => {}
                RefKind::Note | RefKind::Document => {
                    ws.pages.edit(&item.id, |p| p.tags.clear());
                    ws.pages.set_body(&item.id, "Changed", core_model::history::Author::You);
                }
            }
        }
        assert_eq!(remove(&mut ws), 14);
        assert!(!present(&ws));
        assert_eq!(everything(&mut ws), before);
        assert_eq!(&*ws.pages.body(&mine).unwrap(), "See [[Sample: Bed layout]] and #sample\n");
        drop(ws);
        let mut ws = open(&dir);
        assert!(!present(&ws) && ws.notices.is_empty(), "{:?}", ws.notices);
        assert_eq!(everything(&mut ws), before);
    }

    #[test]
    fn own_tasks_in_the_sample_project_stay() {
        let mut ws = open(&scratch("samples-own"));
        add(&mut ws);
        let project = ws.projects.items()[0].id.clone();
        let mine = ws.put("Add", Task { project: Some(project), ..Task::new("Water the lawn") });
        remove(&mut ws);
        assert_eq!(ws.tasks.items().len(), 1);
        assert_eq!(ws.get::<Task>(&mine).unwrap().project, None);
    }

    #[test]
    fn taking_the_removal_back_brings_everything_back() {
        let mut ws = open(&scratch("samples-undo"));
        add(&mut ws);
        let before = everything(&mut ws);
        assert_eq!(remove(&mut ws), 14);
        assert!(ws.take_back(ws.last_step()).is_some());
        assert_eq!(everything(&mut ws), before);
        assert!(present(&ws));
        assert_eq!(remove(&mut ws), 14);
    }
}
