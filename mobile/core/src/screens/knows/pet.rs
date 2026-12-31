use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::data::{PetComputer, PetOne};
use super::sheets::{Confirm, Field};
use crate::app::{App, Cx, How, Part, Screen, Theme};
use crate::kit;
use crate::ui::{Color, Node, Role, center, col, div, hex, row};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PetHere {
    pub lock: bool,
    pub pet: Option<String>,
    pub pets: Vec<PetOne>,
    pub next: u32,
}

impl Default for PetHere {
    fn default() -> Self {
        let first = PetOne { id: "vouy".into(), name: "Vouy".into(), look: "vouy".into(), colour: "white".into(), talk: String::new() };
        Self { lock: true, pet: None, pets: vec![first], next: 1 }
    }
}

pub const MOST: usize = 24;
const LOOKS: [(&str, &str); 6] = [("scout", "Scout"), ("maker", "Maker"), ("critic", "Critic"), ("tester", "Tester"), ("writer", "Writer"), ("keeper", "Keeper")];

impl PetHere {
    pub fn add(&mut self) -> Result<String, String> {
        if self.pets.len() >= MOST {
            return Err("That's as many pets as fit.".into());
        }
        let (look, name) = LOOKS[self.pets.len() % LOOKS.len()];
        self.next += 1;
        let id = format!("pet-{}", self.next);
        self.pets.push(PetOne { id: id.clone(), name: name.into(), look: look.into(), colour: "amber".into(), talk: String::new() });
        self.pet = Some(id.clone());
        Ok(id)
    }

    pub fn change(&mut self, pet: &str, key: &str, value: &Value) {
        let Some(p) = self.pets.iter_mut().find(|p| p.id == pet) else { return };
        let words = value.as_str().map(|w| w.trim().chars().take(60).collect::<String>()).unwrap_or_default();
        match key {
            "name" if !words.is_empty() => p.name = words,
            "talk" => p.talk = words,
            "colour" if COLOURS.iter().any(|c| c.0 == words) => p.colour = words,
            _ => {}
        }
    }

    pub fn remove(&mut self, pet: &str) {
        self.pets.retain(|p| p.id != pet);
        if self.pet.as_deref() == Some(pet) {
            self.pet = None;
        }
    }
}

impl Part for PetHere {
    const NAME: &'static str = "pet";
}

const COLOURS: [(&str, &str, u32); 4] = [("white", "White", 0xffffff), ("silver", "Silver", 0xb9c2dc), ("amber", "Amber", 0xffb066), ("blue", "Blue", 0x86a8ff)];

pub fn colour(t: &Theme, name: &str) -> Color {
    match COLOURS.iter().find(|c| c.0 == name) {
        Some(("white", ..)) | None => t.text,
        Some((_, _, c)) => hex(*c),
    }
}

pub fn lock_eyes(app: &mut App) -> String {
    let here = app.parts.get::<PetHere>();
    if !here.lock {
        return String::new();
    }
    let pet = here.pets.iter().find(|p| Some(&p.id) == here.pet.as_ref()).or(here.pets.first());
    let hue = pet.and_then(|p| COLOURS.iter().find(|c| c.0 == p.colour && c.0 != "white")).map_or(0xff_ffff, |c| c.2);
    format!("{hue:06x}")
}

pub fn sample(app: &mut App) {
    app.parts.set::<PetHere>(|h| {
        if let Some(p) = h.pets.first_mut().filter(|p| p.talk.is_empty()) {
            p.talk = "Dry, but kind".into();
        }
    });
}

#[derive(Default)]
pub struct Pet {
    talk: String,
}

fn set(cx: &mut Cx, pet: &str, key: &str, value: Value) {
    cx.parts.set::<PetHere>(|h| h.change(pet, key, &value));
}

const AWAY: &str = "It shows there once Vouy on your computer is connected to this server.";

fn computer(cx: &mut Cx, on: bool) {
    cx.guess("pet.get", &json!({}), |v| v["computer"] = json!(on));
    cx.post("pet.set", json!({"computer": on}), move |_: &mut Pet, cx, got| match got {
        Ok(v) if on && v["computers"].as_u64() == Some(0) => cx.toast("Connect Vouy on your computer to this server to see it there"),
        Ok(_) => {}
        Err(why) => cx.sorry(why),
    });
}

fn current(cx: &mut Cx) -> Option<PetOne> {
    let here = cx.parts.get::<PetHere>();
    here.pets.iter().find(|p| Some(&p.id) == here.pet.as_ref()).or(here.pets.first()).cloned()
}

fn swatch(t: &Theme, c: Color, on: bool) -> Node {
    let dot = div().size(26.).round(13.).bg(c);
    let inside = if on { center().size(34.).round(17.).border(2., t.text).child(dot) } else { center().size(34.).child(dot) };
    center().wh(38., 44.).role(Role::Button).picked(on).child(inside)
}

impl Pet {
    fn tell(&mut self, cx: &mut Cx, id: &str) {
        let words = self.talk.trim().to_string();
        if words.is_empty() {
            return;
        }
        set(cx, id, "talk", json!(words));
        self.talk.clear();
        cx.blur();
        cx.toast("It talks like that now");
    }
}

impl Screen for Pet {
    fn close(&mut self, cx: &mut Cx) {
        crate::screens::write::hush_search(cx);
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let lock = cx.parts.get::<PetHere>().lock;
        let mut kids = vec![super::heading("Pet")];
        let mut id = String::new();
        let many = cx.parts.get::<PetHere>().pets.len();
        let desk = cx.get::<PetComputer>("pet.get", json!({}));
        {
            {
                match current(cx) {
                    None => kids.push(super::nothing(&t, "No pet yet", "Add one with the plus button.")),
                    Some(p) => {
                        id = p.id.clone();
                        kids.push(row().middle().mt(47.).color(colour(&t, &p.colour)).child(kit::mark(132.)));
                        let swatches: Vec<Node> = COLOURS
                            .iter()
                            .map(|(key, name, _)| {
                                let (pid, key) = (p.id.clone(), key.to_string());
                                swatch(&t, colour(&t, &key), p.colour == key || (p.colour.is_empty() && key == "white")).say(*name).does(move |cx| set(cx, &pid, "colour", json!(key)))
                            })
                            .collect();
                        let (n_id, n_now, k_id, k_now) = (p.id.clone(), p.name.clone(), p.id.clone(), p.talk.clone());
                        let first = kit::grp(
                            &t,
                            [
                                kit::line("Colour", "").right(row().mr(-6.).kids(swatches)).node(&t),
                                kit::line("Name", "").right(kit::val(&t, &p.name)).node(&t).role(Role::Button).say("Name").does(move |cx| {
                                    let pid = n_id.clone();
                                    cx.present(Field::new("Name", &n_now, "Vouy", "Save", move |cx, w| set(cx, &pid, "name", json!(w))), How::Sheet);
                                }),
                                kit::line("How it talks", "").right(kit::val(&t, if p.talk.is_empty() { "Plain" } else { &p.talk })).node(&t).role(Role::Button).say("How it talks").does(move |cx| {
                                    let pid = k_id.clone();
                                    cx.present(
                                        Field::new("How it talks", &k_now, "Dry, but kind", "Save", move |cx, w| set(cx, &pid, "talk", json!(w))).note("A few words. It uses them for the short lines it says."),
                                        How::Sheet,
                                    );
                                }),
                            ],
                        )
                        .mt(74.);
                        let second = kit::grp(
                            &t,
                            [
                                kit::line("Show on the Lock Screen", "")
                                    .right(kit::tog(&t, lock).say("Show on the Lock Screen").switched(|_: &mut Pet, cx, on| cx.parts.set::<PetHere>(|h| h.lock = on)))
                                    .node(&t),
                                kit::line("Show on your computer", "")
                                    .right(kit::tog(&t, desk.data.as_ref().is_some_and(|d| d.computer)).say("Show on your computer").switched(|_: &mut Pet, cx, on| computer(cx, on)))
                                    .node(&t),
                            ],
                        )
                        .mt(14.);
                        kids.extend([first, second]);
                        let why = match (&desk.data, &desk.error) {
                            (Some(d), _) if d.computers == 0 => Some(AWAY.to_string()),
                            (None, Some(e)) => Some(e.clone()),
                            _ => None,
                        };
                        kids.extend(why.map(|w| kit::note(&t, w)));
                    }
                }
            }
        }
        let list = kit::list(cx, "", 200., [col().kids(kids)]);
        let add = kit::part("plus", "New pet").does(|cx| {
            let mut made = Err(String::new());
            cx.parts.set::<PetHere>(|h| made = h.add());
            match made {
                Ok(_) => cx.toast("A new pet is here"),
                Err(why) => cx.sorry(why),
            }
        });
        let (more_id, more_n) = (id.clone(), many);
        let more = kit::part("more", "More").does(move |cx| cx.present(PetMenu { id: more_id.clone(), many: more_n }, How::Menu));
        let tools = kit::clus(&t, [add, more]);
        let pid = id.clone();
        let pill = super::pill(
            cx,
            super::Pill { hint: "Tell Vouy how to talk", text: &self.talk, search: false, key: "talk" },
            |s: &mut Pet, _cx, w| s.talk = w.into(),
            move |s: &mut Pet, cx| s.tell(cx, &pid),
        );
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(tools)), pill])
    }
}

struct PetMenu {
    id: String,
    many: usize,
}

impl Screen for PetMenu {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let pets = cx.parts.get::<PetHere>().pets.clone();
        let mut kids: Vec<Node> = pets
            .iter()
            .map(|p| {
                let id = p.id.clone();
                let mark = if p.id == self.id { "check" } else { "pet" };
                kit::menu_row(&t, mark, &p.name, false).does(move |cx| {
                    let id = id.clone();
                    cx.parts.set::<PetHere>(|h| h.pet = Some(id));
                    cx.back();
                })
            })
            .collect();
        if !self.id.is_empty() {
            kids.push(kit::menu_line());
            let id = self.id.clone();
            let last = self.many <= 1;
            kids.push(kit::menu_row(&t, "trash", "Remove this pet", true).does(move |cx| {
                let id = id.clone();
                cx.back();
                let words = if last { "It leaves this phone. You can add a new one later." } else { "It leaves this phone." };
                cx.present(
                    Confirm::new("Remove this pet?", words, "Remove", move |cx| {
                        cx.parts.set::<PetHere>(|h| h.remove(&id));
                    }),
                    How::Sheet,
                );
            }));
        }
        let w = 240f32.min(cx.room.w - 40.);
        kit::menu(cx, col().left(cx.room.w - 16. - w).top(cx.room.top + 52.).w(w).kids(kids))
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST, PetHere, colour};
    use crate::app::DARK;
    use crate::ui::hex;
    use serde_json::json;

    #[test]
    fn pets_live_on_the_phone() {
        let mut h = PetHere::default();
        assert_eq!(h.pets[0].name, "Vouy");
        let id = h.add().unwrap();
        assert_eq!((h.pet.as_deref(), h.pets.len()), (Some(id.as_str()), 2));
        h.change(&id, "name", &json!("  Pip  "));
        h.change(&id, "colour", &json!("purple"));
        h.change(&id, "name", &json!(""));
        assert_eq!((h.pets[1].name.as_str(), h.pets[1].colour.as_str()), ("Pip", "amber"));
        h.remove(&id);
        assert!(h.pet.is_none() && h.pets.len() == 1);
        while h.pets.len() < MOST {
            h.add().unwrap();
        }
        assert!(h.add().is_err());
        let old: PetHere = serde_json::from_value(json!({"lock": false, "pet": null})).unwrap();
        assert!(!old.lock && old.pets.len() == 1);
    }

    #[test]
    fn white_follows_the_theme() {
        assert_eq!(colour(&DARK, "white"), DARK.text);
        assert_eq!(colour(&DARK, "amber"), hex(0xffb066));
        assert_eq!(colour(&DARK, "nothing"), DARK.text);
    }
}
