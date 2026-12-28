//! Draws the shared parts side by side, for a person to look at. Run it by its
//! name, `cargo test -p desktop -- --ignored looks_of`, and open `target/shots`.
use super::*;
use crate::app::App;
use crate::kit::{self, *};
use crate::shell::Cmd;
use crate::testing::{app_with, shot};
use crate::theme::{Level, Theme, apply, raised_frame};
use core_model::config::{Config, ThemeChoice};
use core_model::projects::Project;
use core_model::tasks::Subtask;
use egui::{Id as Place, Margin, Popup, Rect, UiBuilder, pos2};
use egui_kittest::Harness;

fn app(name: &str, light: bool, size: [f32; 2]) -> Harness<'static, App> {
    let theme = if light { ThemeChoice::Light } else { ThemeChoice::Dark };
    app_with(name, size, Config { theme, ..Config::default() }, |ws| {
        let today = time::today();
        let on = |days: i64| time::add_days(today, days);
        let cards = ws.put("Add", Project::new("Spring cards", Tint::Pink));
        let garden = ws.put("Add", Project::new("Garden plan", Tint::Green));
        let step = |done| Subtask { done, ..Subtask::new("Step") };
        let hour = |h, m| Some(jiff::civil::time(h, m, 0, 0));
        for (title, day, at, length, priority, project, late) in [
            ("Send the signed lease back", None, None, Some(10), Priority::High, None, true),
            (
                "Check the proofs from the printer",
                on(0).into(),
                hour(11, 30),
                Some(45),
                Priority::None,
                Some(&cards),
                false,
            ),
            (
                "Set the inside text of the hare card",
                on(0).into(),
                hour(14, 0),
                Some(90),
                Priority::None,
                Some(&cards),
                false,
            ),
            ("Renew the web address", on(0).into(), None, Some(15), Priority::Medium, Some(&garden), false),
            ("Water the seedlings", on(1).into(), None, Some(5), Priority::Low, Some(&garden), false),
            ("Pick two papers for summer", None, None, None, Priority::None, None, false),
        ] {
            let mut task = Task { priority, project: project.cloned(), ..Task::new(title) };
            task.plan(day, at);
            task.set_minutes(length);
            if late {
                task.due = Some(on(-2));
            }
            if title.starts_with("Check") {
                task.subtasks = vec![step(true), step(true), step(false), step(false), step(false)];
                task.description = "By daylight".into();
            }
            if title.starts_with("Pick") {
                task.done = Some(time::now());
            }
            ws.put("Add", task);
        }
    })
}

/// Draws over the whole window of an app, which gives the shell.
fn sheet(name: &str, light: bool, size: [f32; 2], mut draw: impl FnMut(&mut Ui, &mut Shell) + 'static) {
    let mut source = app(name, light, size);
    source.run_steps(3);
    let app = move |ui: &mut Ui| {
        let shell = &mut source.state_mut().shell;
        crate::fonts::install(ui.ctx());
        // One task is in several lists here.
        ui.ctx().options_mut(|o| o.warn_on_id_clash = false);
        apply(ui.ctx(), if light { Theme::light() } else { Theme::dark() }, true);
        let t = theme();
        ui.painter().rect_filled(ui.ctx().content_rect(), 0, t.canvas);
        draw(ui, shell);
    };
    let builder = Harness::builder().with_size(size).with_pixels_per_point(1.5);
    let mut harness = builder.renderer(crate::testing::Raster::default()).build_ui(app);
    harness.run_steps(4);
    let began = std::time::Instant::now();
    harness.run_steps(200);
    println!("{name}: {:.0} us for each frame", began.elapsed().as_micros() as f64 / 200.0);
    let theme = if light { "light" } else { "dark" };
    shot(&mut harness, &format!("{name}-{theme}"));
}

fn at(ui: &mut Ui, x: f32, y: f32, width: f32, title: &str, add: impl FnOnce(&mut Ui)) {
    let rect = Rect::from_min_size(pos2(x, y), vec2(width, 400.0));
    let mut child = ui.new_child(UiBuilder::new().id_salt(title).max_rect(rect));
    child.spacing_mut().item_spacing = vec2(8.0, 0.0);
    Txt::detail(title).show(&mut child);
    child.add_space(10.0);
    add(&mut child);
}

fn list(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    raised_frame(ui, Margin::same(5), 10, Level::Two, |ui| {
        ui.set_width(width - 10.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

fn controls(ui: &mut Ui, _: &mut Shell) {
    let t = theme();
    at(ui, 32.0, 28.0, 560.0, "Buttons: primary, secondary, plain, danger, off, small", |ui| {
        ui.horizontal(|ui| {
            Btn::primary("New task").icon("plus").show(ui);
            Btn::secondary("Open link").show(ui);
            Btn::plain("Filter").icon("filter").show(ui);
            Btn::danger("Delete").show(ui);
            Btn::primary("Start").enabled(false).show(ui);
            Btn::secondary("Pick a day").small().show(ui);
            IconBtn::new("more", "More").show(ui);
            IconBtn::new("inspector", "Details").on(true).show(ui);
        });
    });
    at(ui, 32.0, 108.0, 520.0, "Focus by keyboard: 2 px accent ring, 2 px away", |ui| {
        ui.horizontal(|ui| {
            let button = Btn::secondary("Open link").show(ui);
            kit::ring(ui, button.rect, 7);
            ui.add_space(8.0);
            let mark = checkbox(ui, false, "Box", t.muted);
            kit::ring(ui, mark.rect.shrink(2.0), 5);
        });
    });
    at(ui, 32.0, 196.0, 540.0, "Property chips: set and not set. Tags and states", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let pink = t.tint(Tint::Pink).solid;
            property(ui, Property::Ring(pink, 0.62), "Project", Some("Spring cards"), false);
            property(ui, Property::Icon("calendar"), "Day", Some("Today, 11:30"), false);
            property(ui, Property::Icon("flag"), "Priority", None, false);
            ui.add_space(8.0);
            tag_chip(ui, "print", Tint::Pink);
            tag_chip(ui, "Doing", Tint::Blue);
            tag_chip(ui, "Week 47", Tint::Neutral);
        });
    });
    at(ui, 32.0, 278.0, 560.0, "Fields: at rest, focused", |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            Field::new("a", "Name").width(142.0).show(ui, &mut String::new());
            let garden = Field::new("b", "Name").width(142.0);
            ui.memory_mut(|m| m.request_focus(garden.id()));
            garden.show(ui, &mut "Garden".into());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                let wrong = Field::new("c", "Day").width(152.0);
                wrong.show(ui, &mut "31 feb".into());
            });
        });
    });
    at(ui, 32.0, 384.0, 560.0, "Segments, switch, checkbox, stepper", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            segmented(ui, &mut 1, &[(0, "Day"), (1, "Week"), (2, "Month")]);
            toggle(ui, &mut true, "On");
            toggle(ui, &mut false, "Off");
            checkbox(ui, false, "Open", t.muted);
            checkbox(ui, true, "Done", t.muted);
            stepper(ui, "Today", ["Before", "After"]);
        });
    });
    at(ui, 32.0, 662.0, 460.0, "Empty state", |ui| {
        ui.add_space(30.0);
        empty(
            ui,
            "inbox",
            "Nothing in the inbox",
            "What has no day and no project waits here.",
            Some(("plus", "Add a task")),
        );
    });
    at(ui, 600.0, 28.0, 240.0, "Menu", |ui| {
        list(ui, 240.0, |ui| {
            Item::new("Open in a new tab").icon("external").keys("Ctrl Enter").show(ui);
            Item::new("Add to favorites").icon("star").show(ui);
            Item::new("Plan a day").icon("calendar").keys("D").show(ui);
            submenu(ui, Item::new("State").icon("board"), 100.0, |_| {});
            Item::new("Duplicate").icon("duplicate").keys("Ctrl D").show(ui);
            menu_line(ui);
            Item::new("Move to the trash").icon("trash").keys("Del").danger().show(ui);
        });
    });
    at(ui, 600.0, 304.0, 240.0, "Color: a number picks", |ui| {
        list(ui, 240.0, |ui| _ = tint_menu(ui, Some(Tint::Green)));
    });
    at(ui, 600.0, 656.0, 240.0, "Rows in a sidebar", |ui| {
        let ground = Rect::from_min_size(ui.cursor().min, vec2(240.0, 226.0));
        ui.painter().rect_filled(ground, 10, t.sidebar);
        let mut child = ui.new_child(UiBuilder::new().max_rect(ground.shrink(8.0)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.y = 0.0;
        SideRow::new(1, "today", "Today").count(7).selected(true).show(ui, |_| {});
        SideRow::new(2, "inbox", "Inbox").count(4).show(ui, |_| {});
        side_label(ui, "Projects", false, |ui| _ = IconBtn::new("plus", "New project").small().show(ui));
        SideRow::new(3, "", "Spring cards").ring(t.tint(Tint::Pink).solid, 0.62).count(8).show(ui, |_| {});
        SideRow::new(4, "", "Studio").dotted(t.tint(Tint::Blue).solid).count(3).show(ui, |_| {});
    });
    at(ui, 920.0, 28.0, 280.0, "Icons", |ui| {
        list(ui, 270.0, |ui| _ = icon_menu(ui, Some("star"), Some(Tint::Purple)));
    });
    at(ui, 920.0, 590.0, 480.0, "Events and planned tasks", |ui| {
        let from = ui.cursor().min;
        let place = |x: f32, y: f32| Rect::from_min_size(from + vec2(x, y), vec2(150.0, 46.0));
        let event = Block::event("Landlord", Tint::Blue).under("10:30 to 11:30");
        let task = |done| Block::task("Set the text", Tint::Pink, done).under("1 h 30");
        event.show(ui, Place::unique("e1"), place(0.0, 0.0), "Landlord");
        event.past(true).show(ui, Place::unique("e2"), place(160.0, 0.0), "Landlord");
        task(false).show(ui, Place::unique("t1"), place(0.0, 58.0), "Set the text");
        task(true).show(ui, Place::unique("t2"), place(160.0, 58.0), "Set the text");
        drop_block(ui, place(320.0, 58.0), "14:00 to 15:30", "1 h 30");
        let running = Block::event("Now running", Tint::Green).under("10:30 to 11:30");
        let words = running.show(ui, Place::unique("e4"), place(160.0, 114.0), "Now").words;
        now_line(
            ui.painter(),
            egui::Rangef::new(from.x + 14.0, from.x + 480.0),
            from.y + 136.0,
            &[(place(160.0, 114.0), words)],
        );
        for (i, block) in [event, task(false), task(true)].into_iter().enumerate() {
            let line = Rect::from_min_size(from + vec2(160.0 * i as f32, 176.0), vec2(150.0, 20.0));
            block.under("10:30").show(ui, Place::unique(("line", i)), line, "Line");
        }
    });
}

fn rows(ui: &mut Ui, shell: &mut Shell) {
    let tasks: Vec<Task> = shell.ws.tasks.items().to_vec();
    let today = shell.today;
    at(ui, 24.0, 10.0, 900.0, "List", |ui| {
        list_bar(ui, "All tasks", "28", |ui| {
            Btn::primary("New task").icon("plus").show(ui);
            IconBtn::new("more", "More").show(ui);
        });
        ui.horizontal(|ui| {
            let choices = [(0, "list", "List"), (1, "board", "Board"), (2, "week", "Week"), (3, "matrix", "Matrix")];
            segments(ui, &mut 0, &choices);
            tab_words(ui, &mut 0, &[(0, "All"), (1, "Pinned"), (2, "Reading")]);
            chip(ui, Some("sort"), "Group: Day", None, false);
        });
        ui.add_space(8.0);
        add_row(ui, "Add a task", "N");
        list_head(ui, "Late", "1", None, |ui| _ = Btn::word("Move to today").show(ui));
        for (i, task) in tasks.iter().enumerate() {
            if i == 1 {
                list_head(ui, "Today", "5", Some(true), |_| {});
            }
            let row =
                TaskRow { task, selected: i == 1, joined: [false; 2], project: true, day: Some(today), height: TASK };
            row.show_as(ui, shell, RowLook { tools: true, ..RowLook::default() });
        }
        list_head(ui, "On a project", "", None, |_| {});
        for task in tasks.iter().take(4) {
            let row = TaskRow { task, selected: false, joined: [false; 2], project: false, day: None, height: TASK };
            row.show_as(ui, shell, RowLook { wide_day: true, pick_day: true, ..RowLook::default() });
        }
    });
    at(ui, 24.0, 690.0, 380.0, "Narrow", |ui| {
        for task in tasks.iter().take(4) {
            TaskRow { task, selected: false, joined: [false; 2], project: true, day: None, height: 44.0 }.show_as(
                ui,
                shell,
                RowLook::default(),
            );
        }
    });
    at(ui, 430.0, 690.0, 490.0, "Table", |ui| {
        let columns = [
            Column::new("Name", "notes", 0.0).sorted(Some(true)),
            Column::new("Project", "projects", 130.0),
            Column::new("Words", "", 90.0).right(),
        ];
        let table = Table::new("t", &columns);
        table.head(ui, None);
        for (i, name) in ["Print notes", "Studio wall", "Paper"].into_iter().enumerate() {
            table.row(ui, i, name, i == 1, |ui, column| {
                _ = match column {
                    0 => Txt::new(name).medium().show(ui),
                    1 => tag_chip(ui, "print", tag_tint("print")),
                    _ => Txt::detail("1240").even().show(ui),
                }
            });
        }
    });
    at(ui, 960.0, 10.0, 264.0, "Board", |ui| {
        let t = theme();
        let lane = Rect::from_min_size(ui.cursor().min, vec2(264.0, 460.0));
        ui.painter().rect_filled(lane, 10, t.lane);
        let mut child = ui.new_child(UiBuilder::new().max_rect(lane.shrink(8.0)));
        child.spacing_mut().item_spacing.y = 8.0;
        for (i, task) in tasks.iter().enumerate() {
            BoardCard { task, selected: i == 2, project: true, dragged: i == 4 }.show(&mut child, shell);
        }
    });
    at(ui, 1240.0, 10.0, 216.0, "Month", |ui| {
        let events = |day: Date| if day.day() % 5 == 0 { (vec![Tint::Pink, Tint::Blue], 2) } else { (vec![], 0) };
        let choice = shell.dates(false);
        SmallMonth { choice, selected: Some(time::add_days(today, 3)), events: &events }.show(ui, Place::unique("m"));
    });
    at(ui, 1240.0, 250.0, 216.0, "Rings", |ui| {
        ui.horizontal(|ui| {
            for share in [0.0, 0.1, 0.5, 1.0] {
                let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                progress_ring(ui.painter(), rect.center(), 14.0, theme().tint(Tint::Green).solid, share);
            }
        });
    });
    at(ui, 1220.0, 330.0, 200.0, "Day and length", |ui| {
        ui.horizontal(|ui| {
            for name in ["Plan", "Length"] {
                let button = Btn::secondary(name).show(ui);
                let popup = button.id.with("popup");
                if name == "Plan" && !Popup::is_id_open(ui.ctx(), popup) {
                    Popup::open_id(ui.ctx(), popup);
                    ui.data_mut(|d| d.insert_temp(popup.with("typed"), "fri 3pm".to_string()));
                }
                if name == "Plan" {
                    let now = Plan::on(time::add_days(today, 2));
                    plan_menu(&button, now, shell.dates(true), false);
                }
            }
        });
    });
}

#[test]
#[ignore = "it draws pictures to look at"]
fn looks_of_the_parts() {
    for light in [true, false] {
        sheet("parts", light, [1440.0, 900.0], controls);
        sheet("rows", light, [1470.0, 920.0], rows);
    }
}

#[test]
#[ignore = "it draws pictures to look at"]
fn looks_of_messages_and_a_dialog() {
    for light in [true, false] {
        let name = if light { "light" } else { "dark" };
        let mut app = app("messages", light, [900.0, 600.0]);
        let toasts = &mut app.state_mut().shell.toasts;
        toasts.offer("Moved 2 tasks to the trash", "Undo", Cmd::Undo);
        toasts.sign("trash");
        toasts.error("The file could not be written.");
        toasts.ask("The timer ran on for 3 h.", vec![("Keep 24 min", Cmd::Undo), ("All", Cmd::Undo)], None);
        app.run_steps(3);
        shot(&mut app, &format!("messages-{name}"));
        sheet("dialog", light, [900.0, 400.0], |ui, _| {
            let text = "Its 6 tasks and 5 pages stay. They only leave the project. You can bring it back from the trash for 30 days.";
            confirm(ui.ctx(), "delete", "Delete Garden plan?", text, "Delete", true);
        });
    }
}
