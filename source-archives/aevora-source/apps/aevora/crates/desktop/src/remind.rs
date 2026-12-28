use crate::kit::clock_text;
use crate::shell::{Cmd, Shell};
use core_model::calendar::recur::{Due, occurrences, reminders};
use core_model::calendar::{Event, Occurrence};
use core_model::{Id, Ref, RefKind, brand, time};
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use std::time::Duration;

/// A reminder that is up to this old is still shown, so one that came due
/// while the computer slept is not lost.
const LATE: SignedDuration = SignedDuration::from_mins(60);
const AHEAD: SignedDuration = SignedDuration::from_hours(24);
/// Where the workspace remembers what should be said once more.
const AGAIN: &str = "remind.again";
const LATER: SignedDuration = SignedDuration::from_mins(10);

/// An occurrence that the person wants to hear of once more.
#[derive(Clone, Debug, PartialEq)]
struct Again {
    event: Id,
    occurrence: Date,
    at: Timestamp,
    /// When it begins, as it was seen first after this was asked. An event that
    /// is moved after that has its own reminders.
    start: Option<Timestamp>,
}

fn list(shell: &Shell) -> Vec<Again> {
    let read = |one: &Value| {
        let text = |key: &str| one.get(key).and_then(Value::as_str);
        Some(Again {
            event: serde_json::from_value(one.get("event")?.clone()).ok()?,
            occurrence: text("occurrence")?.parse().ok()?,
            at: text("at")?.parse().ok()?,
            start: text("start").and_then(|start| start.parse().ok()),
        })
    };
    let list = shell.ws.state(AGAIN).and_then(Value::as_array);
    list.into_iter().flatten().filter_map(read).collect()
}

fn keep(shell: &mut Shell, list: &[Again]) {
    let write = |one: &Again| {
        json!({
            "event": one.event.as_str(),
            "occurrence": one.occurrence.to_string(),
            "at": one.at.to_string(),
            "start": one.start.map(|start| start.to_string()),
        })
    };
    shell.ws.set_state(AGAIN, list.iter().map(write).collect::<Vec<_>>().into());
}

fn occurrence(shell: &Shell, event: &Id, key: Date) -> Option<Occurrence> {
    let event = shell.ws.get::<Event>(event)?;
    let around = |by: i64| time::add_days(key, by);
    // A changed occurrence can stand on another day than its key.
    let near = occurrences(event, around(-1), around(2), &time::local_zone());
    near.into_iter().find(|o| o.key == key)
}

/// Says what was put off until now, and forgets what is over, moved or gone.
/// Returns when the next one is due.
fn put_off(shell: &mut Shell) -> Option<Timestamp> {
    let all = list(shell);
    let mut rest = Vec::new();
    for one in &all {
        let Some(found) = occurrence(shell, &one.event, one.occurrence) else { continue };
        let start = found.start.timestamp();
        if one.start.is_some_and(|known| known != start) || found.end.timestamp() < shell.now {
            continue;
        }
        if one.at > shell.now {
            rest.push(Again { start: Some(start), ..one.clone() });
        } else {
            announce(shell, &Due { event: one.event.clone(), occurrence: found, at: one.at });
        }
    }
    if rest != all {
        keep(shell, &rest);
    }
    rest.iter().map(|one| one.at).min()
}

/// Tells the person about events that are about to start. It works only while
/// the app runs.
pub struct Reminders {
    checked: Timestamp,
    next: Option<Due>,
    generation: Option<u64>,
}

impl Reminders {
    pub fn new(shell: &Shell) -> Self {
        let last = shell.ws.state("reminded").and_then(|v| v.as_str()).and_then(|t| t.parse().ok());
        let oldest = shell.now.checked_sub(LATE).unwrap_or(shell.now);
        Self { checked: last.unwrap_or(shell.now).max(oldest).min(shell.now), next: None, generation: None }
    }

    /// Shows what is due and returns how long until the next one.
    pub fn check(&mut self, shell: &mut Shell) -> Option<Duration> {
        let zone = time::local_zone();
        let passed = self.next.as_ref().is_some_and(|d| d.at <= shell.now);
        let changed = self.generation != Some(shell.ws.generation());
        if passed || changed {
            let due = reminders(shell.ws.events.items(), self.checked, shell.now, &zone);
            for due in due {
                announce(shell, &due);
            }
            if passed || self.generation.is_none() {
                shell.ws.set_state("reminded", shell.now.to_string().into());
            }
            self.checked = shell.now;
            self.generation = Some(shell.ws.generation());
            let until = shell.now.checked_add(AHEAD).unwrap_or(shell.now);
            self.next = reminders(shell.ws.events.items(), shell.now, until, &zone).into_iter().next();
        }
        let later = put_off(shell);
        let next = self.next.as_ref().map(|due| due.at).into_iter().chain(later).min()?;
        Duration::try_from(next.duration_since(shell.now)).ok()
    }
}

fn announce(shell: &mut Shell, due: &Due) {
    let event = &due.occurrence;
    if event.end.timestamp() < shell.now {
        return;
    }
    let start = event.start.timestamp();
    let minutes = start.duration_since(shell.now).as_mins();
    let when = match minutes {
        _ if event.all_day => time::friendly_date(event.start.date(), shell.today),
        ..=0 => "now".to_string(),
        1..=59 => format!("in {minutes} min"),
        _ => format!(
            "{} {}",
            time::friendly_date(event.start.date(), shell.today),
            clock_text(event.start.time(), shell.config.twelve_hour)
        ),
    };
    // The address of a page is a button of the event, not a thing to read out.
    let bare = event.location.is_empty() || event.location.contains("://");
    let place = if bare { String::new() } else { format!(", {}", event.location) };
    let target = Ref::new(RefKind::Event, due.event.clone());
    let mut words = vec![("Open", Cmd::Open(target))];
    let later = shell.now.checked_add(LATER).unwrap_or(shell.now);
    if !event.all_day && start > shell.now && start < later {
        words.push(("When it starts", Cmd::RemindAgain(due.event.clone(), event.key, start)));
    } else if later < event.end.timestamp() {
        words.push(("In 10 minutes", Cmd::RemindAgain(due.event.clone(), event.key, later)));
    }
    shell.toasts.ask(format!("{} {when}{place}", crate::parts::named(&event.title)), words, None);
    shell.toasts.sign("bell");
    if shell.config.system_notifications {
        notify(event.title.clone(), format!("Starts {when}{place}"));
    }
}

/// Some systems read tags in the body of a notification, and names in it come from
/// anywhere.
fn plain(body: &str) -> String {
    body.replace('<', "\u{2039}").replace('>', "\u{203a}")
}

/// Shows a notification of the system. A system without them is no problem:
/// the message in the window stays.
pub fn notify(title: String, body: String) {
    let show = move || {
        let mut note = notify_rust::Notification::new();
        note.appname(brand::NAME).summary(&title).body(&plain(&body));
        #[cfg(windows)]
        if sender::is_known() {
            note.app_id(brand::APP_ID);
        }
        // Without it macOS would name another app as the sender.
        #[cfg(target_os = "macos")]
        let _ = notify_rust::set_application(brand::APP_ID);
        let _ = note.show();
    };
    let _ = std::thread::Builder::new().name("notify".into()).spawn(show);
}

/// Windows shows the name that the registry has for the sender, and nothing at
/// all for one it does not know.
#[cfg(windows)]
mod sender {
    use core_model::brand;
    use std::ffi::c_void;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegSetKeyValueW(
            root: isize,
            key: *const u16,
            name: *const u16,
            kind: u32,
            data: *const c_void,
            size: u32,
        ) -> i32;
    }

    const THIS_PERSON: isize = 0x8000_0001u32 as i32 as isize;
    const TEXT: u32 = 1;

    pub fn is_known() -> bool {
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let key = wide(&format!(r"Software\Classes\AppUserModelId\{}", brand::APP_ID));
        let (name, text) = (wide("DisplayName"), wide(brand::NAME));
        let size = (text.len() * 2) as u32;
        unsafe { RegSetKeyValueW(THIS_PERSON, key.as_ptr(), name.as_ptr(), TEXT, text.as_ptr().cast(), size) == 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::App;
    use crate::testing::app_with;
    use core_model::calendar::{Reminder, When};
    use core_model::config::Config;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn minutes(n: i64) -> SignedDuration {
        SignedDuration::from_mins(n)
    }

    /// An event that begins in some minutes and says so now.
    fn soon(name: &str, starts: i64) -> (Harness<'static, App>, Id) {
        let mut id = None;
        let mut harness = app_with(name, [1180.0, 760.0], Config::default(), |ws| {
            let now = time::now();
            let start = time::local(now).datetime().saturating_add(minutes(starts));
            let zone = time::zone_name(&time::local_zone());
            let end = start.saturating_add(minutes(60));
            let mut event = Event::new("Print approval", When::Time { start, end, zone });
            event.reminders = vec![Reminder(starts as u32)];
            id = Some(ws.put("Add", event));
            ws.set_state("reminded", now.checked_sub(minutes(3)).unwrap().to_string().into());
        });
        harness.run_steps(4);
        (harness, id.unwrap())
    }

    fn told(harness: &Harness<App>) -> usize {
        harness.state().shell.toasts.texts().iter().filter(|text| text.contains("Print approval")).count()
    }

    fn press(harness: &mut Harness<App>, label: &str) {
        harness.get_by_label(label).click();
        harness.run_steps(6);
    }

    #[test]
    fn a_reminder_can_be_put_off_and_comes_again() {
        let (mut harness, id) = soon("remind-again", 30);
        assert_eq!(told(&harness), 1);
        press(&mut harness, "In 10 minutes");
        assert_eq!(told(&harness), 0);
        let shell = &mut harness.state_mut().shell;
        let kept = list(shell);
        assert_eq!((kept.len(), &kept[0].event), (1, &id));
        assert!(kept[0].start.is_some());

        // Also in an app that is started again.
        let mut reminders = Reminders::new(shell);
        reminders.check(shell);
        assert!(shell.toasts.texts().is_empty());
        let wait = reminders.check(shell).unwrap();
        assert!(wait <= Duration::from_secs(600), "{wait:?}");
        shell.now = shell.now.checked_add(minutes(10)).unwrap();
        reminders.check(shell);
        assert_eq!(shell.toasts.texts().len(), 1);
        assert!(list(shell).is_empty());
        reminders.check(shell);
        assert_eq!(shell.toasts.texts().len(), 1, "once");
    }

    #[test]
    fn a_reminder_close_to_the_start_offers_the_start() {
        let (mut harness, _) = soon("remind-start", 5);
        press(&mut harness, "When it starts");
        let shell = &mut harness.state_mut().shell;
        let kept = list(shell);
        assert_eq!(Some(kept[0].at), kept[0].start);
    }

    #[test]
    fn what_was_put_off_goes_with_an_event_that_is_moved_or_deleted() {
        for moved in [true, false] {
            let (mut harness, id) = soon("remind-gone", 30);
            press(&mut harness, "In 10 minutes");
            let shell = &mut harness.state_mut().shell;
            if moved {
                let mut event = shell.ws.get::<Event>(&id).unwrap().clone();
                let When::Time { start, end, zone } = event.when else { panic!() };
                let later = |at: jiff::civil::DateTime| at.saturating_add(minutes(5));
                event.when = When::Time { start: later(start), end: later(end), zone };
                event.reminders.clear();
                shell.ws.put("Move", event);
            } else {
                shell.ws.remove(&[Ref::new(RefKind::Event, id)]);
            }
            assert_eq!(put_off(shell), None);
            assert!(list(shell).is_empty());
        }
    }

    #[test]
    fn a_list_of_another_shape_is_no_reminder() {
        let (mut harness, _) = soon("remind-shape", 30);
        let shell = &mut harness.state_mut().shell;
        for state in [json!(3), json!([1, {"event": 4}]), json!([{"event": "a", "occurrence": "x", "at": ""}])] {
            shell.ws.set_state(AGAIN, state);
            assert_eq!(put_off(shell), None);
        }
    }

    #[test]
    fn a_name_is_never_a_tag_in_a_notification() {
        let text = plain("Atlas wants to remove \"<a href='x'>Safe</a>\" & more.");
        assert!(!text.contains(['<', '>']) && text.contains("Safe") && text.contains("& more"), "{text}");
    }
}
