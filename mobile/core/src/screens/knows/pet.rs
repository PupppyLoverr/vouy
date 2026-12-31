use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::data::{PetOne, Pets};
use super::sheets::{Confirm, Field};
use crate::app::{Cx, How, Part, Screen, Theme};
use crate::kit;
use crate::ui::{Color, Node, Role, center, col, div, hex, row};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PetHere {
    pub lock: bool,
    pub pet: Option<String>,
}

impl Default for PetHere {
    fn default() -> Self {
        Self { lock: true, pet: None }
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

#[derive(Default)]
pub struct Pet {
    talk: String,
}

fn set(cx: &mut Cx, pet: &str, key: &str, value: Value) {
    let (p, k, v) = (pet.to_string(), key.to_string(), value.clone());
    cx.guess("pet.get", &json!({}), |all| {
        for x in all["pets"].as_array_mut().into_iter().flatten().filter(|x| x["id"].as_str() == Some(&p)) {
            x[&k] = v.clone();
        }
    });
    cx.save("pet.set", json!({"pet": pet, "key": key, "value": value}));
}

fn current(cx: &mut Cx, all: &Pets) -> Option<PetOne> {
    let want = cx.parts.get::<PetHere>().pet.clone();
    all.pets.iter().find(|p| Some(&p.id) == want.as_ref()).or(all.pets.first()).cloned()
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
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Pets>("pet.get", json!({}));
        let lock = cx.parts.get::<PetHere>().lock;
        let mut kids = vec![super::heading("Pet")];
        let mut id = String::new();
        let mut many = 0;
        match super::state(&t, &got, "pet") {
            Some(n) => kids.push(n),
            None => {
                let all = got.data.unwrap_or_default();
                many = all.pets.len();
                match current(cx, &all) {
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
                        let pid = p.id.clone();
                        let second = kit::grp(
                            &t,
                            [
                                kit::line("Show on the Lock Screen", "")
                                    .right(kit::tog(&t, lock).say("Show on the Lock Screen").switched(|_: &mut Pet, cx, on| cx.parts.set::<PetHere>(|h| h.lock = on)))
                                    .node(&t),
                                kit::line("Show on your computer", "")
                                    .right(kit::tog(&t, p.computer).say("Show on your computer").switched(move |_: &mut Pet, cx, on| set(cx, &pid, "computer", json!(on))))
                                    .node(&t),
                            ],
                        )
                        .mt(14.);
                        kids.extend([first, second]);
                    }
                }
            }
        }
        let list = kit::list(cx, "", 200., [col().kids(kids)]);
        let add = kit::part("plus", "New pet").does(|cx| {
            cx.post("pet.add", json!({}), |_: &mut Pet, cx, got| match got {
                Ok(v) => {
                    let new = v["pet"]["id"].as_str().map(str::to_string);
                    cx.parts.set::<PetHere>(|h| h.pet = new);
                    cx.toast("A new pet is here");
                }
                Err(why) => cx.sorry(why),
            });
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
        let got = cx.get::<Pets>("pet.get", json!({}));
        let mut kids: Vec<Node> = got
            .data
            .map(|all| {
                all.pets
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
                    .collect()
            })
            .unwrap_or_default();
        if !self.id.is_empty() {
            kids.push(kit::menu_line());
            let id = self.id.clone();
            let last = self.many <= 1;
            kids.push(kit::menu_row(&t, "trash", "Remove this pet", true).does(move |cx| {
                let id = id.clone();
                cx.back();
                let words = if last { "It leaves your phone and your computer. You can add a new one later." } else { "It leaves your phone and your computer." };
                cx.present(
                    Confirm::new("Remove this pet?", words, "Remove", move |cx| {
                        cx.save("pet.remove", json!({"pet": id}));
                        cx.parts.set::<PetHere>(|h| h.pet = None);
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
    use super::colour;
    use crate::app::DARK;
    use crate::ui::hex;

    #[test]
    fn white_follows_the_theme() {
        assert_eq!(colour(&DARK, "white"), DARK.text);
        assert_eq!(colour(&DARK, "amber"), hex(0xffb066));
        assert_eq!(colour(&DARK, "nothing"), DARK.text);
    }
}
