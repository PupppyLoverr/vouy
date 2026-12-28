//! What the tests of the whole window look at here.

use super::Mode;
use crate::App;
use crate::route::Route;
use crate::views::cases::Case;
use eframe::egui::Key;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

type Window = Harness<'static, App>;

fn turn_to(harness: &mut Window, mode: Mode) {
    let key = [Key::D, Key::W, Key::M, Key::A][mode as usize];
    harness.key_press(key);
    harness.run_steps(4);
}

fn case(name: &'static str, act: fn(&mut Window)) -> Case {
    Case { name, route: |_| Route::Calendar, act, reach: true, look: true }
}

pub fn cases() -> Vec<Case> {
    vec![
        case("calendar-day", |h| turn_to(h, Mode::Day)),
        case("calendar-week", |h| turn_to(h, Mode::Week)),
        case("calendar-month", |h| turn_to(h, Mode::Month)),
        case("calendar-agenda", |h| turn_to(h, Mode::Agenda)),
        case("calendar-new", |h| {
            turn_to(h, Mode::Week);
            h.key_press(Key::E);
            h.run_steps(4);
        }),
        case("calendar-zones", |h| {
            turn_to(h, Mode::Week);
            h.state_mut().shell.config.second_zone = Some("Asia/Tokyo".into());
            h.run_steps(4);
        }),
        Case {
            reach: false,
            ..case("calendar-color", |h| {
                turn_to(h, Mode::Week);
                h.key_press(Key::E);
                h.run_steps(4);
                h.get_by_role_and_label(Role::Button, "Color: Blue").click();
                h.run_steps(4);
            })
        },
    ]
}
