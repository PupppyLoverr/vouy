use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use vouy_mobile::app::{App, Cmd, Event, Host, Room};
use vouy_mobile::ui::{Item, Kind};

struct Quiet;

impl Host for Quiet {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.6
    }

    fn key_get(&self, _: String) -> Option<String> {
        None
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

#[derive(Default)]
struct Page {
    items: HashMap<u64, Item>,
    order: Vec<u64>,
}

#[derive(Default)]
struct Phone {
    pages: HashMap<u32, Page>,
    shapes: HashSet<u32>,
    open: Vec<u32>,
    missing: Vec<String>,
}

impl Phone {
    fn run(&mut self, cmds: Vec<Cmd>) {
        for cmd in cmds {
            match cmd {
                Cmd::Open { surface, .. } | Cmd::Root { surface, .. } => {
                    if self.pages.get(&surface).is_none_or(|p| p.order.is_empty()) {
                        self.missing.push(format!("page {surface} opened before anything was drawn on it"));
                    }
                    self.open.push(surface);
                }
                Cmd::Close { surface } => {
                    self.pages.remove(&surface);
                    self.open.retain(|s| *s != surface);
                }
                Cmd::Draw { surface, patch } => {
                    self.shapes.extend(patch.shapes.iter().map(|s| s.id));
                    let page = self.pages.entry(surface).or_default();
                    for id in &patch.gone {
                        page.items.remove(id);
                    }
                    for item in patch.put {
                        if let Kind::Shape { shape, .. } = item.kind
                            && !self.shapes.contains(&shape)
                        {
                            self.missing.push(format!("icon {shape} was used before its drawing arrived"));
                        }
                        page.items.insert(item.id, item);
                    }
                    for n in patch.nudges {
                        if !page.items.contains_key(&n.id) {
                            self.missing.push(format!("item {} moved before it was drawn", n.id));
                        }
                    }
                    if let Some(order) = patch.order {
                        page.order = order;
                    }
                }
                _ => {}
            }
        }
    }
}

#[test]
fn the_phone_is_told_everything_each_sample_screen_draws() {
    let names: Vec<String> = include_str!("names.txt").lines().map(str::to_string).collect();
    assert_eq!(names.len(), 111);
    let mut wrong = Vec::new();
    for name in names {
        let dir = std::env::temp_dir().join(format!("vouy-mirror-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let at = dir.display().to_string();
        let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        let tablet = name == "XTablet";
        let room = Room { w: if tablet { 1180. } else { 390. }, h: if tablet { 820. } else { 844. }, top: 47., bottom: 34., ..Default::default() };
        let mut phone = Phone::default();
        phone.run(app.event(Event::Start { room, dark: true, still: true, tablet, zone: 0, screen: Some(name.clone()) }));
        phone.run(app.settle(Duration::from_millis(400)));
        let top = app.at_top().expect("a page");
        let drawn = app.top_canvas().expect("a page").list();
        if phone.open.last() != Some(&top) {
            wrong.push(format!("{name}: page {top} was never opened, the phone shows {:?}", phone.open));
        }
        let Some(page) = phone.pages.get(&top) else { continue };
        if page.order != drawn.iter().map(|i| i.id).collect::<Vec<_>>() {
            wrong.push(format!("{name}: {} items in order, {} drawn", page.order.len(), drawn.len()));
        }
        let lost = drawn.iter().filter(|i| page.items.get(&i.id).is_none_or(|p| p != &***i)).count();
        if lost > 0 {
            wrong.push(format!("{name}: {lost} of {} items are missing or old", drawn.len()));
        }
        let bare: HashSet<u32> = page.items.values().filter_map(|i| if let Kind::Shape { shape, .. } = i.kind { Some(shape) } else { None }).filter(|s| !phone.shapes.contains(s)).collect();
        if !bare.is_empty() {
            wrong.push(format!("{name}: {} icons without a drawing", bare.len()));
        }
        wrong.extend(phone.missing.iter().map(|m| format!("{name}: {m}")));
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
